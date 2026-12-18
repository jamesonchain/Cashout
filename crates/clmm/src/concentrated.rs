//! A sell walked across initialized ticks, as Whirlpool and Raydium CLMM execute it.
//!
//! Within one tick range the pool behaves like a constant product pool with virtual reserves
//! x = L / sqrt(P) and y = L * sqrt(P). Selling token A moves the price down; when it reaches an
//! initialized tick, the tick's liquidity_net is subtracted. Selling B moves it up and adds it.
//! The integer rounding of the programs differs from this by far less than a basis point.

use crate::math::sqrt_price_at_tick;

/// One initialized tick: its index and the liquidity that changes when the price crosses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TickLiquidity {
    pub tick: i32,
    pub liquidity_net: i128,
}

/// A pool's state, in raw token units.
#[derive(Debug, Clone, PartialEq)]
pub struct ConcentratedPool {
    /// sqrt(raw B per raw A).
    pub sqrt_price: f64,
    pub tick_current: i32,
    pub liquidity: u128,
    /// The swap fee as a fraction of the input, for example 0.003.
    pub fee_rate: f64,
    /// Initialized ticks known from the fetched tick arrays, in any order.
    pub ticks: Vec<TickLiquidity>,
    /// The tick range the fetched arrays cover. Beyond it the liquidity is unknown.
    pub known_range: (i32, i32),
}

/// The result of a simulated sell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SellResult {
    /// Raw units of the output token.
    pub amount_out: f64,
    /// Raw units of the input token consumed, fees included.
    pub amount_in: f64,
    /// True when the sell reached the edge of the known ticks before using all its input.
    pub exhausted_known_range: bool,
}

impl ConcentratedPool {
    /// Sells `amount_in` raw units of A (`a_to_b`) or B and returns what the pool pays out.
    pub fn sell(&self, amount_in: f64, a_to_b: bool) -> SellResult {
        let mut ticks = self.ticks.clone();
        ticks.sort_by_key(|tick| tick.tick);
        let mut sqrt_price = self.sqrt_price;
        let mut liquidity = self.liquidity as f64;
        let mut current = self.tick_current;
        let mut remaining = (amount_in * (1.0 - self.fee_rate)).max(0.0);
        let mut out = 0.0;
        loop {
            if remaining <= 0.0 {
                return SellResult {
                    amount_out: out,
                    amount_in,
                    exhausted_known_range: false,
                };
            }
            let next = if a_to_b {
                ticks.iter().rev().find(|tick| tick.tick <= current)
            } else {
                ticks.iter().find(|tick| tick.tick > current)
            };
            // Past the last known tick the walk stops at the edge of the fetched range.
            let edge = if a_to_b {
                self.known_range.0
            } else {
                self.known_range.1
            };
            let (target_tick, crossing) = match next {
                Some(tick) => (tick.tick, Some(*tick)),
                None => (edge, None),
            };
            let target = sqrt_price_at_tick(target_tick);
            let moves_correctly = if a_to_b {
                target < sqrt_price
            } else {
                target > sqrt_price
            };
            if moves_correctly && liquidity > 0.0 {
                let needed = if a_to_b {
                    liquidity * (1.0 / target - 1.0 / sqrt_price)
                } else {
                    liquidity * (target - sqrt_price)
                };
                if remaining < needed {
                    let next_sqrt = if a_to_b {
                        liquidity * sqrt_price / (liquidity + remaining * sqrt_price)
                    } else {
                        sqrt_price + remaining / liquidity
                    };
                    out += step_out(liquidity, sqrt_price, next_sqrt, a_to_b);
                    return SellResult {
                        amount_out: out,
                        amount_in,
                        exhausted_known_range: false,
                    };
                }
                out += step_out(liquidity, sqrt_price, target, a_to_b);
                remaining -= needed;
            }
            sqrt_price = target;
            let Some(tick) = crossing else {
                return SellResult {
                    amount_out: out,
                    amount_in,
                    exhausted_known_range: true,
                };
            };
            if a_to_b {
                liquidity -= tick.liquidity_net as f64;
                current = tick.tick - 1;
            } else {
                liquidity += tick.liquidity_net as f64;
                current = tick.tick;
            }
            liquidity = liquidity.max(0.0);
        }
    }
}

/// Output of moving the price from `from` to `to` with constant liquidity.
fn step_out(liquidity: f64, from: f64, to: f64, a_to_b: bool) -> f64 {
    if a_to_b {
        liquidity * (from - to)
    } else {
        liquidity * (1.0 / from - 1.0 / to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::sqrt_price_at_tick;

    fn full_range(liquidity: u128, ticks: Vec<TickLiquidity>) -> ConcentratedPool {
        ConcentratedPool {
            sqrt_price: sqrt_price_at_tick(0),
            tick_current: 0,
            liquidity,
            fee_rate: 0.003,
            ticks,
            known_range: (-443_636, 443_636),
        }
    }

    #[test]
    fn one_range_matches_constant_product_with_virtual_reserves() {
        let liquidity = 1_000_000_000_u128;
        let pool = full_range(liquidity, vec![]);
        // At price 1 the virtual reserves are x = y = L.
        let amount = 50_000_000.0;
        let net = amount * 0.997;
        let expected = liquidity as f64 * net / (liquidity as f64 + net);
        for a_to_b in [true, false] {
            let result = pool.sell(amount, a_to_b);
            assert!(
                (result.amount_out / expected - 1.0).abs() < 1e-9,
                "{a_to_b}: {result:?}"
            );
            assert!(!result.exhausted_known_range);
        }
    }

    #[test]
    fn crossing_a_tick_where_liquidity_ends_pays_less() {
        let liquidity = 1_000_000_000_i128;
        // Liquidity in [-200, 200] only: crossing -200 downwards removes it all.
        let bounded = full_range(
            liquidity as u128,
            vec![
                TickLiquidity {
                    tick: -200,
                    liquidity_net: liquidity,
                },
                TickLiquidity {
                    tick: 200,
                    liquidity_net: -liquidity,
                },
            ],
        );
        let unbounded = full_range(liquidity as u128, vec![]);
        let small = 1_000_000.0;
        assert!(
            (bounded.sell(small, true).amount_out / unbounded.sell(small, true).amount_out - 1.0)
                .abs()
                < 1e-9
        );
        let large = 500_000_000.0;
        let capped = bounded.sell(large, true);
        assert!(capped.amount_out < unbounded.sell(large, true).amount_out);
        // All the B in [-200, 0] is L * (1 - sqrt(1.0001^-200)), and no more.
        let all_b = liquidity as f64 * (1.0 - sqrt_price_at_tick(-200));
        assert!((capped.amount_out / all_b - 1.0).abs() < 1e-9);
        assert!(capped.exhausted_known_range);
    }
}
