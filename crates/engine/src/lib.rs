//! Pure exit estimation engine.
//!
//! The engine never claims to be a quote. It estimates a sell path from the
//! latest indexed pool snapshots and exposes every deduction separately.

const ROUTING_SLICES: usize = 200;
const CLEAN_RATE: f64 = 0.98;
const STUCK_RATE: f64 = 0.10;

#[derive(Clone, Debug)]
pub struct PoolSnapshot {
    pub reserve_usd: f64,
    pub fee_bps: f64,
    pub effective_depth_factor: f64,
    pub volume_24h_usd: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RiskFlags {
    pub lp_removed_24h_pct: f64,
    pub thin_pool: bool,
    pub single_pool_dependence: bool,
    pub churn: bool,
    pub pool_age_under_3_days: bool,
    pub holder_concentration: bool,
    pub mint_authority_active: bool,
    pub freeze_authority_active: bool,
    pub tokenized_stock: bool,
}

#[derive(Clone, Debug)]
pub struct ExitInput {
    pub spot_price_usd: f64,
    pub position_usd: f64,
    pub pools: Vec<PoolSnapshot>,
    pub flags: RiskFlags,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deductions {
    pub stuck_usd: f64,
    pub fees_usd: f64,
    pub price_impact_usd: f64,
}

impl Deductions {
    pub fn total(&self) -> f64 {
        self.stuck_usd + self.fees_usd + self.price_impact_usd
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CurvePoint {
    pub size_usd: f64,
    pub exit_usd: f64,
    pub haircut_pct: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimeToExit {
    pub hours: f64,
    pub take_home_usd: f64,
    pub hourly_slice_usd: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExitResult {
    pub paper_usd: f64,
    pub exit_usd: f64,
    pub haircut_pct: f64,
    pub deductions: Deductions,
    pub max_clean_exit_usd: f64,
    pub curve: Vec<CurvePoint>,
    pub time_to_exit: TimeToExit,
    pub flags: RiskFlags,
    pub confidence: u8,
}

#[derive(Clone, Copy)]
struct RouteOutput {
    gross: f64,
    net: f64,
}

fn pool_depth(pool: &PoolSnapshot) -> f64 {
    (pool.reserve_usd / 2.0 * pool.effective_depth_factor.clamp(0.5, 6.0)).max(0.0)
}

fn pool_output(pool: &PoolSnapshot, amount: f64, spot: f64, with_fee: bool) -> f64 {
    let depth = pool_depth(pool);
    if depth <= 0.0 || amount <= 0.0 {
        return 0.0;
    }
    let fee = if with_fee {
        (pool.fee_bps / 10_000.0).clamp(0.0, 0.99)
    } else {
        0.0
    };
    spot * depth * amount * (1.0 - fee) / (depth + amount * (1.0 - fee))
}

fn route(pools: &[PoolSnapshot], amount: f64, spot: f64) -> RouteOutput {
    if amount <= 0.0 || pools.is_empty() {
        return RouteOutput {
            gross: 0.0,
            net: 0.0,
        };
    }
    let slice = amount / ROUTING_SLICES as f64;
    let mut used = vec![0.0; pools.len()];
    let mut gross = 0.0;
    let mut net = 0.0;
    for _ in 0..ROUTING_SLICES {
        let mut best = 0_usize;
        let mut best_rate = f64::MIN;
        for (index, pool) in pools.iter().enumerate() {
            let rate = (pool_output(pool, used[index] + slice, spot, true)
                - pool_output(pool, used[index], spot, true))
                / slice;
            if rate > best_rate {
                best_rate = rate;
                best = index;
            }
        }
        let pool = &pools[best];
        gross += pool_output(pool, used[best] + slice, spot, false)
            - pool_output(pool, used[best], spot, false);
        net += pool_output(pool, used[best] + slice, spot, true)
            - pool_output(pool, used[best], spot, true);
        used[best] += slice;
    }
    RouteOutput { gross, net }
}

fn sellable_limit(pools: &[PoolSnapshot], position: f64, spot: f64) -> f64 {
    let mut low = 0.0;
    let mut high = position.max(0.0);
    for _ in 0..48 {
        let mid = (low + high) / 2.0;
        let output = route(pools, mid, spot).net;
        if mid <= 0.0 || output / mid >= STUCK_RATE {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

fn clean_limit(pools: &[PoolSnapshot], sellable: f64, spot: f64) -> f64 {
    let mut low = 0.0;
    let mut high = sellable;
    for _ in 0..48 {
        let mid = (low + high) / 2.0;
        let output = route(pools, mid, spot).net;
        if mid <= 0.0 || output / mid >= CLEAN_RATE {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

fn curve(pools: &[PoolSnapshot], position: f64, spot: f64, sellable: f64) -> Vec<CurvePoint> {
    let max_size = position.max(1.0);
    (0..40)
        .map(|index| {
            let ratio = index as f64 / 39.0;
            let size = 10_f64.powf(ratio * max_size.log10());
            let effective = size.min(sellable);
            let output = route(pools, effective, spot).net;
            CurvePoint {
                size_usd: size,
                exit_usd: output,
                haircut_pct: if size > 0.0 {
                    (size - output) / size * 100.0
                } else {
                    0.0
                },
            }
        })
        .collect()
}

fn slow_exit(pools: &[PoolSnapshot], position: f64, spot: f64) -> TimeToExit {
    let hourly_volume = pools
        .iter()
        .map(|pool| pool.volume_24h_usd.max(0.0))
        .sum::<f64>()
        / 24.0;
    let hourly_slice = (hourly_volume * 0.10).max(0.01);
    let slices = (position / hourly_slice).ceil().max(1.0);
    TimeToExit {
        hours: slices,
        take_home_usd: route(pools, hourly_slice.min(position), spot).net
            * (position / hourly_slice).min(slices),
        hourly_slice_usd: hourly_slice,
    }
}

fn confidence(input: &ExitInput) -> u8 {
    let liquidity = input
        .pools
        .iter()
        .map(|pool| pool.reserve_usd.max(0.0))
        .sum::<f64>();
    let mut score = 35.0
        + (input.pools.len().min(4) as f64 * 10.0)
        + (liquidity / (liquidity + input.position_usd.max(1.0)) * 35.0);
    if input.flags.mint_authority_active && !input.flags.tokenized_stock {
        score -= 10.0;
    }
    score.clamp(0.0, 100.0).round() as u8
}

pub fn estimate(input: &ExitInput) -> ExitResult {
    let paper = input.position_usd.max(0.0);
    let spot = input.spot_price_usd.max(0.0);
    let sellable = sellable_limit(&input.pools, paper, spot);
    let route_output = route(&input.pools, sellable, spot);
    let deductions = Deductions {
        stuck_usd: (paper - sellable).max(0.0),
        fees_usd: (route_output.gross - route_output.net).max(0.0),
        price_impact_usd: (sellable - route_output.gross).max(0.0),
    };
    let exit = route_output.net;
    let haircut = if paper > 0.0 {
        deductions.total() / paper * 100.0
    } else {
        0.0
    };
    ExitResult {
        paper_usd: paper,
        exit_usd: exit,
        haircut_pct: haircut,
        deductions,
        max_clean_exit_usd: clean_limit(&input.pools, sellable, spot),
        curve: curve(&input.pools, paper, spot, sellable),
        time_to_exit: slow_exit(&input.pools, paper, spot),
        flags: input.flags.clone(),
        confidence: confidence(input),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn input(position: f64) -> ExitInput {
        ExitInput {
            spot_price_usd: 1.0,
            position_usd: position,
            pools: vec![PoolSnapshot {
                reserve_usd: 100_000.0,
                fee_bps: 30.0,
                effective_depth_factor: 1.0,
                volume_24h_usd: 50_000.0,
            }],
            flags: RiskFlags::default(),
        }
    }

    proptest! {
        #[test]
        fn invariants_hold(position in 0.01_f64..1_000_000.0) {
            let result = estimate(&input(position));
            prop_assert!(result.exit_usd <= result.paper_usd + 0.0001);
            prop_assert!(result.deductions.stuck_usd >= 0.0 && result.deductions.fees_usd >= 0.0 && result.deductions.price_impact_usd >= 0.0);
            prop_assert!((result.deductions.total() - (result.paper_usd - result.exit_usd)).abs() < 0.001);
        }
    }

    #[test]
    fn curve_has_forty_points_and_is_non_increasing_in_rate() {
        let result = estimate(&input(100_000.0));
        assert_eq!(result.curve.len(), 40);
        for pair in result.curve.windows(2) {
            let first_rate = pair[0].exit_usd / pair[0].size_usd;
            let second_rate = pair[1].exit_usd / pair[1].size_usd;
            assert!(second_rate <= first_rate + 0.0001);
        }
    }
    #[test]
    fn empty_pools_produce_all_stuck_value() {
        let mut value = input(100.0);
        value.pools.clear();
        let result = estimate(&value);
        assert_eq!(result.exit_usd, 0.0);
        assert_eq!(result.deductions.stuck_usd, 100.0);
    }
}
