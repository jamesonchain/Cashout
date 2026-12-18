//! Orca Whirlpool accounts, decoded with the layout in programs/whirlpool/src/state of
//! github.com/orca-so/whirlpools.

use crate::bytes::{DecodeError, expect_discriminator, i32_at, key_at, u16_at, u128_at};

/// sha256("account:Whirlpool")[..8].
pub const WHIRLPOOL_DISCRIMINATOR: [u8; 8] = [63, 149, 209, 12, 225, 128, 99, 9];
/// Whirlpool::LEN: 8 + 261 + 384.
pub const WHIRLPOOL_LEN: usize = 653;

/// The pool fields a sell simulation needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Whirlpool {
    pub tick_spacing: u16,
    pub fee_tier_index_seed: u16,
    /// Hundredths of a basis point: 3000 is 0.30 percent.
    pub fee_rate: u16,
    pub liquidity: u128,
    pub sqrt_price_x64: u128,
    pub tick_current_index: i32,
    pub token_mint_a: [u8; 32],
    pub token_vault_a: [u8; 32],
    pub token_mint_b: [u8; 32],
    pub token_vault_b: [u8; 32],
}

impl Whirlpool {
    /// Field offsets follow the struct order after the 8 byte discriminator.
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        expect_discriminator(data, WHIRLPOOL_DISCRIMINATOR)?;
        if data.len() < WHIRLPOOL_LEN {
            return Err(DecodeError::TooShort {
                needed: WHIRLPOOL_LEN,
                len: data.len(),
            });
        }
        let pool = Self {
            tick_spacing: u16_at(data, 41)?,
            fee_tier_index_seed: u16_at(data, 43)?,
            fee_rate: u16_at(data, 45)?,
            liquidity: u128_at(data, 49)?,
            sqrt_price_x64: u128_at(data, 65)?,
            tick_current_index: i32_at(data, 81)?,
            token_mint_a: key_at(data, 101)?,
            token_vault_a: key_at(data, 133)?,
            token_mint_b: key_at(data, 181)?,
            token_vault_b: key_at(data, 213)?,
        };
        if pool.tick_spacing == 0 {
            return Err(DecodeError::Invalid("tick spacing"));
        }
        Ok(pool)
    }

    /// The swap fee as a fraction of the input.
    pub fn fee_fraction(&self) -> f64 {
        f64::from(self.fee_rate) / 1_000_000.0
    }

    /// Pools whose fee tier seed differs from the tick spacing use an adaptive fee tier, whose
    /// fee also depends on an oracle account. Only the base fee is modelled for them.
    pub fn has_adaptive_fee(&self) -> bool {
        self.fee_tier_index_seed != self.tick_spacing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    const SOL: &str = "So11111111111111111111111111111111111111112";
    const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";

    fn base58(key: &[u8; 32]) -> String {
        // Minimal base58 for test assertions only.
        const ALPHABET: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
        let mut digits = vec![0_u8];
        for byte in key {
            let mut carry = u32::from(*byte);
            for digit in digits.iter_mut() {
                carry += u32::from(*digit) << 8;
                *digit = (carry % 58) as u8;
                carry /= 58;
            }
            while carry > 0 {
                digits.push((carry % 58) as u8);
                carry /= 58;
            }
        }
        let zeros = key.iter().take_while(|byte| **byte == 0).count();
        let mut text: String = std::iter::repeat_n('1', zeros).collect();
        text.extend(
            digits
                .iter()
                .rev()
                .skip_while(|digit| **digit == 0)
                .map(|digit| ALPHABET[*digit as usize] as char),
        );
        text
    }

    #[test]
    fn decodes_the_recorded_sol_usdc_whirlpool() {
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let pool = Whirlpool::decode(&fixture::account(&json, "/pool_data")).expect("decodes");
        assert_eq!(base58(&pool.token_mint_a), SOL);
        assert_eq!(base58(&pool.token_mint_b), USDC);
        assert_eq!(pool.tick_spacing, 4);
        assert!(pool.liquidity > 0);
        // The price must agree with the current tick: raw USDC per raw lamport near 1.0001^tick.
        let price = crate::math::sqrt_price_from_x64(pool.sqrt_price_x64).powi(2);
        let at_tick = 1.0001_f64.powi(pool.tick_current_index);
        assert!(price >= at_tick && price < at_tick * 1.0001);
        assert!(pool.fee_fraction() > 0.0 && pool.fee_fraction() < 0.01);
    }

    #[test]
    fn refuses_other_accounts() {
        assert_eq!(
            Whirlpool::decode(&[0_u8; 653]),
            Err(DecodeError::WrongDiscriminator)
        );
        let mut short = WHIRLPOOL_DISCRIMINATOR.to_vec();
        short.extend([0_u8; 100]);
        assert!(matches!(
            Whirlpool::decode(&short),
            Err(DecodeError::TooShort { .. })
        ));
    }
}
