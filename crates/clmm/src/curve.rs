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
}
