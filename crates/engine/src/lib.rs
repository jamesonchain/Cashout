//! Pure exit estimation engine.
//!
//! The engine never claims to be a quote. It estimates a sell path from the
//! latest indexed pool snapshots and exposes every deduction separately.

pub mod pairs;

const ROUTING_SLICES: usize = 200;
const CLEAN_RATE: f64 = 0.98;
const STUCK_RATE: f64 = 0.10;

#[derive(Clone, Debug, Default)]
pub struct PoolSnapshot {
    pub reserve_usd: f64,
    pub fee_bps: f64,
    pub effective_depth_factor: f64,
    pub volume_24h_usd: f64,
    /// A sell simulated on the pool's real ticks or bins: (dollars sold at spot, dollars received
    /// after the pool fee), rising from (0, 0). When present it replaces the constant product
    /// curve; past the last point the pool pays nothing more.
    pub exit_curve: Option<std::sync::Arc<Vec<(f64, f64)>>>,
}

/// Linear interpolation on an exit curve, flat past its last point.
fn curve_output(curve: &[(f64, f64)], amount: f64) -> f64 {
    let mut previous = (0.0, 0.0);
    for &(input, output) in curve {
        if amount <= input {
            let span = input - previous.0;
            return if span > 0.0 {
                previous.1 + (output - previous.1) * (amount - previous.0) / span
            } else {
                output
            };
        }
        previous = (input, output);
    }
    previous.1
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

fn pool_output(pool: &PoolSnapshot, amount: f64, _spot: f64, with_fee: bool) -> f64 {
    if let Some(curve) = &pool.exit_curve {
        if amount <= 0.0 {
            return 0.0;
        }
        let net = curve_output(curve, amount);
        // The curve is after fees; the fee free figure separates the fee from the impact.
        let fee = (pool.fee_bps / 10_000.0).clamp(0.0, 0.99);
        return if with_fee { net } else { net / (1.0 - fee) };
    }
    let depth = pool_depth(pool);
    if depth <= 0.0 || amount <= 0.0 {
        return 0.0;
    }
    let fee = if with_fee {
        (pool.fee_bps / 10_000.0).clamp(0.0, 0.99)
    } else {
        0.0
    };
    depth * amount * (1.0 - fee) / (depth + amount * (1.0 - fee))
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

/// One point of the simulator curve with the full deduction breakdown at that size.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailedCurvePoint {
    pub size_usd: f64,
    pub exit_usd: f64,
    pub haircut_pct: f64,
    pub deductions: Deductions,
}

/// Total indexed depth, the sum of pool reserves in USD.
pub fn total_depth_usd(pools: &[PoolSnapshot]) -> f64 {
    pools.iter().map(|pool| pool.reserve_usd.max(0.0)).sum()
}

/// Sale sizes the simulator should cover: ten dollars up to about three times total depth.
pub fn simulator_max_usd(pools: &[PoolSnapshot]) -> f64 {
    (total_depth_usd(pools) * 3.0).max(100.0)
}

/// Deductions for selling `size` with the same rules as `estimate`.
fn breakdown(pools: &[PoolSnapshot], size: f64, spot: f64) -> (f64, Deductions) {
    let sellable = sellable_limit(pools, size, spot);
    let output = route(pools, sellable, spot);
    (
        output.net,
        Deductions {
            stuck_usd: (size - sellable).max(0.0),
            fees_usd: (output.gross - output.net).max(0.0),
            price_impact_usd: (sellable - output.gross).max(0.0),
        },
    )
}

/// `points` log spaced sizes from `min_size` to `max_size`, each with its own deductions,
/// so a client can interpolate any slider position without another request.
pub fn detailed_curve(
    pools: &[PoolSnapshot],
    spot: f64,
    min_size: f64,
    max_size: f64,
    points: usize,
) -> Vec<DetailedCurvePoint> {
    let low = min_size.max(0.01);
    let high = max_size.max(low * 1.01);
    let steps = points.max(2);
    (0..steps)
        .map(|index| {
            let ratio = index as f64 / (steps - 1) as f64;
            let size = 10_f64.powf(low.log10() + ratio * (high.log10() - low.log10()));
            let (exit, deductions) = breakdown(pools, size, spot);
            DetailedCurvePoint {
                size_usd: size,
                exit_usd: exit,
                haircut_pct: deductions.total() / size * 100.0,
                deductions,
            }
        })
        .collect()
}

/// The largest sale that keeps at least 98 percent of spot, independent of any position size.
pub fn largest_clean_exit_usd(pools: &[PoolSnapshot], spot: f64) -> f64 {
    let sellable = sellable_limit(pools, simulator_max_usd(pools), spot);
    clean_limit(pools, sellable, spot)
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
                exit_curve: None,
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
    fn an_exit_curve_that_copies_constant_product_changes_nothing() {
        let plain = input(20_000.0);
        let mut curved = plain.clone();
        // Sample the same constant product formula the engine uses: depth 50_000, fee 30 bps.
        let points = (1..=400)
            .map(|step| {
                let amount = f64::from(step) * 250.0;
                let net = amount * 0.997;
                (amount, 50_000.0 * net / (50_000.0 + net))
            })
            .collect();
        curved.pools[0].exit_curve = Some(std::sync::Arc::new(points));
        let a = estimate(&plain).exit_usd;
        let b = estimate(&curved).exit_usd;
        assert!((a / b - 1.0).abs() < 1e-4, "{a} against {b}");
    }

    #[test]
    fn a_pool_that_runs_out_caps_the_exit() {
        let mut capped = input(20_000.0);
        // The simulated sell stops paying after 5_000 dollars.
        capped.pools[0].exit_curve = Some(std::sync::Arc::new(vec![
            (5_000.0, 4_900.0),
            (100_000.0, 4_900.0),
        ]));
        let result = estimate(&capped);
        assert!((result.exit_usd - 4_900.0).abs() < 1e-6);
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
    fn detailed_curve_reconciles_and_spans_the_range() {
        let pools = input(1.0).pools;
        let max = simulator_max_usd(&pools);
        assert_eq!(max, 300_000.0);
        let curve = detailed_curve(&pools, 1.0, 10.0, max, 60);
        assert_eq!(curve.len(), 60);
        assert!((curve[0].size_usd - 10.0).abs() < 1e-9);
        assert!((curve[59].size_usd - max).abs() < 1e-6);
        for point in &curve {
            let gap = point.size_usd - point.exit_usd - point.deductions.total();
            assert!(
                gap.abs() < 0.001,
                "deductions must reconcile at {}",
                point.size_usd
            );
        }
        for pair in curve.windows(2) {
            assert!(pair[1].haircut_pct + 1e-9 >= pair[0].haircut_pct);
        }
    }

    #[test]
    fn detailed_curve_matches_estimate_at_the_same_size() {
        let pools = input(1.0).pools;
        let curve = detailed_curve(&pools, 1.0, 5_000.0, 50_000.0, 2);
        let direct = estimate(&input(50_000.0));
        assert!((curve[1].exit_usd - direct.exit_usd).abs() < 0.01);
    }

    #[test]
    fn largest_clean_exit_is_not_capped_by_position() {
        let pools = input(1.0).pools;
        let clean = largest_clean_exit_usd(&pools, 1.0);
        // A $500 position caps the per position clean limit at $500; the true limit is about $870.
        let small = estimate(&input(500.0));
        assert!(small.max_clean_exit_usd <= 500.0 + 1e-6);
        assert!(clean > 860.0 && clean < 880.0);
        let at_clean = estimate(&input(clean));
        assert!(at_clean.haircut_pct <= 2.0 + 0.01);
        let beyond = estimate(&input(clean * 1.2));
        assert!(beyond.haircut_pct > 2.0);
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
