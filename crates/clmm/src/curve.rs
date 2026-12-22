//! A pool's simulated sells expressed in dollars, for the exit engine.

use crate::model::PoolModel;

/// Dollar sizes the curve is sampled at: about 10 to 5 million dollars, 35 percent apart.
pub fn sample_sizes_usd() -> Vec<f64> {
    (0..45).map(|step| 10.0 * 1.35_f64.powi(step)).collect()
}

/// What one side of the trade is worth.
#[derive(Debug, Clone, Copy)]
pub struct Leg<'a> {
    pub mint: &'a [u8; 32],
    pub decimals: u8,
    pub price_usd: f64,
}

/// (dollars sold at spot, dollars received after fees) for each sample size, rising from zero.
/// None when the pool does not trade the token or a price is missing. Points stop where the
/// simulation ran past the fetched ticks or bins, so the engine treats the rest as unknown depth.
pub fn usd_exit_curve(
    model: &PoolModel,
    sold: Leg<'_>,
    received: Leg<'_>,
    now: i64,
) -> Option<Vec<(f64, f64)>> {
    if !(sold.price_usd > 0.0 && received.price_usd > 0.0) {
        return None;
    }
    let sold_scale = 10_f64.powi(i32::from(sold.decimals));
    let received_scale = 10_f64.powi(i32::from(received.decimals));
    let mut curve = Vec::new();
    for size in sample_sizes_usd() {
        let raw = size / sold.price_usd * sold_scale;
        let result = model.sell(sold.mint, raw, now)?;
        curve.push((
            size,
            result.amount_out / received_scale * received.price_usd,
        ));
        if result.exhausted_known_range {
            break;
        }
    }
    Some(curve)
}

/// Dollar exit curve for selling `sold` into `first` for an intermediate token, then selling all of
/// that into `second` for `received`. Points stop where either hop runs past its known depth.
pub fn two_hop_usd_curve(
    first: &PoolModel,
    second: &PoolModel,
    sold: Leg<'_>,
    middle_mint: &[u8; 32],
    received: Leg<'_>,
    now: i64,
) -> Option<Vec<(f64, f64)>> {
    if !(sold.price_usd > 0.0 && received.price_usd > 0.0) {
        return None;
    }
    let sold_scale = 10_f64.powi(i32::from(sold.decimals));
    let received_scale = 10_f64.powi(i32::from(received.decimals));
    let mut curve = Vec::new();
    for size in sample_sizes_usd() {
        let hop_one = first.sell(sold.mint, size / sold.price_usd * sold_scale, now)?;
        let hop_two = second.sell(middle_mint, hop_one.amount_out, now)?;
        curve.push((
            size,
            hop_two.amount_out / received_scale * received.price_usd,
        ));
        if hop_one.exhausted_known_range || hop_two.exhausted_known_range {
            break;
        }
    }
    Some(curve)
}

/// A pool that pays back less than this share of the smallest sample sale has no usable depth
/// at the current price, whatever reserve an index reports for it.
pub const EMPTY_POOL_RATIO: f64 = 0.5;

/// Why a simulated pool counts as empty, or None when it has usable depth.
pub fn empty_reason(curve: &[(f64, f64)]) -> Option<String> {
    match curve.first() {
        None => Some("the simulation returned no points".to_owned()),
        Some(&(size, received)) if received < size * EMPTY_POOL_RATIO => Some(format!(
            "pays {received:.2} dollars for a {size:.0} dollar sale, so it holds no usable liquidity near the price"
        )),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::concentrated::{ConcentratedPool, TickLiquidity};

    #[test]
    fn curve_prices_raw_output_in_dollars_and_stops_at_the_known_edge() {
        // Token A has 6 decimals at 2 dollars; token B has 9 decimals at 100 dollars. One raw A
        // buys one raw B before fees, so 1 dollar of A (500_000 raw) buys 500_000 raw B = 0.05 dollars.
        // About 51_000 A (102_000 dollars) moves the price to tick -1_000, inside the sampled sizes.
        let liquidity: u128 = 10_u128.pow(12);
        let pool = ConcentratedPool {
            sqrt_price: 1.0,
            tick_current: 0,
            liquidity,
            fee_rate: 0.0,
            ticks: vec![TickLiquidity {
                tick: -1_000,
                liquidity_net: liquidity as i128,
            }],
            known_range: (-1_000, 1_000),
        };
        let model = PoolModel::Ticks {
            pool,
            mint_a: [1; 32],
            mint_b: [2; 32],
        };
        let curve = usd_exit_curve(
            &model,
            Leg {
                mint: &[1; 32],
                decimals: 6,
                price_usd: 2.0,
            },
            Leg {
                mint: &[2; 32],
                decimals: 9,
                price_usd: 100.0,
            },
            0,
        )
        .expect("curve");
        let (size, received) = curve[0];
        assert_eq!(size, 10.0);
        assert!((received / (10.0 * 0.05) - 1.0).abs() < 1e-4);
        assert!(curve.windows(2).all(|pair| pair[1].1 >= pair[0].1));
        assert!(
            curve.len() < sample_sizes_usd().len(),
            "stops once the known ticks run out"
        );
        assert!(
            usd_exit_curve(
                &model,
                Leg {
                    mint: &[9; 32],
                    decimals: 6,
                    price_usd: 2.0
                },
                Leg {
                    mint: &[2; 32],
                    decimals: 9,
                    price_usd: 100.0
                },
                0
            )
            .is_none()
        );
    }

    #[test]
    fn pools_that_pay_back_less_than_half_are_empty() {
        assert_eq!(empty_reason(&[(10.0, 9.9), (100.0, 98.0)]), None);
        let reason = empty_reason(&[(10.0, 0.0), (100.0, 0.0)]).expect("empty");
        assert!(reason.contains("no usable liquidity"));
        assert!(empty_reason(&[(10.0, 4.99)]).is_some());
        assert!(empty_reason(&[]).is_some());
    }

    #[test]
    fn two_hops_chain_the_output_of_the_first_into_the_second() {
        let pool = |liquidity: u128| ConcentratedPool {
            sqrt_price: 1.0,
            tick_current: 0,
            liquidity,
            fee_rate: 0.01,
            ticks: vec![],
            known_range: (-443_636, 443_636),
        };
        // Token [1] trades 1:1 for middle [2], which trades 1:1 for SOL-like [3]; deep pools.
        let first = PoolModel::Ticks {
            pool: pool(10_u128.pow(14)),
            mint_a: [1; 32],
            mint_b: [2; 32],
        };
        let second = PoolModel::Ticks {
            pool: pool(10_u128.pow(14)),
            mint_a: [2; 32],
            mint_b: [3; 32],
        };
        let curve = two_hop_usd_curve(
            &first,
            &second,
            Leg {
                mint: &[1; 32],
                decimals: 6,
                price_usd: 1.0,
            },
            &[2; 32],
            Leg {
                mint: &[3; 32],
                decimals: 6,
                price_usd: 1.0,
            },
            0,
        )
        .expect("curve");
        // Two one percent fees: 10 dollars become about 9.801 dollars, within one basis point.
        assert!(
            (curve[0].1 / (10.0 * 0.99 * 0.99) - 1.0).abs() < 1e-4,
            "{:?}",
            curve[0]
        );
        assert!(
            two_hop_usd_curve(
                &first,
                &second,
                Leg {
                    mint: &[9; 32],
                    decimals: 6,
                    price_usd: 1.0
                },
                &[2; 32],
                Leg {
                    mint: &[3; 32],
                    decimals: 6,
                    price_usd: 1.0
                },
                0
            )
            .is_none()
        );
    }
}
