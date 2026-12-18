//! Price math shared by tick based pools (Whirlpool and Raydium CLMM, both Uniswap v3 style).
//!
//! Prices are raw token units of B per raw unit of A. Square root prices are Q64.64 onchain.

/// 2^64, the Q64.64 scale.
pub const Q64: f64 = 18_446_744_073_709_551_616.0;

/// A Q64.64 square root price as a float.
pub fn sqrt_price_from_x64(sqrt_price_x64: u128) -> f64 {
    sqrt_price_x64 as f64 / Q64
}

/// The square root price at a tick: sqrt(1.0001^tick).
pub fn sqrt_price_at_tick(tick: i32) -> f64 {
    1.0001_f64.powf(f64::from(tick) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn q64_and_tick_prices_agree() {
        assert_eq!(sqrt_price_from_x64(1 << 64), 1.0);
        assert_eq!(sqrt_price_at_tick(0), 1.0);
        // 1.0001^100 = 1.010049662...
        assert!((sqrt_price_at_tick(100).powi(2) - 1.010_049_662_092_876).abs() < 1e-12);
        // Whirlpool MIN_SQRT_PRICE_X64 = 4295048016 is the price at tick -443636.
        let min = sqrt_price_from_x64(4_295_048_016);
        assert!((min / sqrt_price_at_tick(-443_636) - 1.0).abs() < 1e-6);
    }
}
