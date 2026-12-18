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

/// The Whirlpool program on mainnet.
pub const PROGRAM_ID: solana_pubkey::Pubkey =
    solana_pubkey::pubkey!("whirLbMiicVdio4qvUfM5KAg6Ct8VwpYzGff3uctyCc");

/// The tick array address: seeds "tick_array", the whirlpool and the start tick as decimal text
/// (rust-sdk/client/src/pda/tick_array.rs).
pub fn tick_array_address(
    whirlpool: &solana_pubkey::Pubkey,
    start_tick_index: i32,
) -> solana_pubkey::Pubkey {
    let start = start_tick_index.to_string();
    solana_pubkey::Pubkey::find_program_address(
        &[b"tick_array", whirlpool.as_ref(), start.as_bytes()],
        &PROGRAM_ID,
    )
    .0
}

/// sha256("account:TickArray")[..8]: the fixed tick array.
pub const FIXED_TICK_ARRAY_DISCRIMINATOR: [u8; 8] = [69, 97, 189, 190, 110, 7, 66, 187];
/// sha256("account:DynamicTickArray")[..8].
pub const DYNAMIC_TICK_ARRAY_DISCRIMINATOR: [u8; 8] = [17, 216, 246, 142, 225, 199, 218, 56];
/// Ticks per array, TICK_ARRAY_SIZE.
pub const TICK_ARRAY_SIZE: i32 = 88;
/// Tick::LEN in a fixed array: initialized (1), liquidity_net (16), liquidity_gross (16),
/// two fee growths (32) and three reward growths (48).
const FIXED_TICK_LEN: usize = 113;
/// DynamicTickData::LEN, after a one byte Borsh enum tag.
const DYNAMIC_TICK_DATA_LEN: usize = 112;

/// The initialized ticks in one tick array, with their liquidity_net.
pub fn decode_tick_array(
    data: &[u8],
    tick_spacing: u16,
) -> Result<(i32, Vec<crate::concentrated::TickLiquidity>), DecodeError> {
    use crate::bytes::{i128_at, u8_at};
    use crate::concentrated::TickLiquidity;
    let spacing = i32::from(tick_spacing);
    let start = i32_at(data, 8)?;
    let mut ticks = Vec::new();
    if expect_discriminator(data, FIXED_TICK_ARRAY_DISCRIMINATOR).is_ok() {
        // start_tick_index (4), then 88 packed ticks, then the whirlpool key.
        for index in 0..TICK_ARRAY_SIZE as usize {
            let offset = 12 + index * FIXED_TICK_LEN;
            if u8_at(data, offset)? == 1 {
                ticks.push(TickLiquidity {
                    tick: start + index as i32 * spacing,
                    liquidity_net: i128_at(data, offset + 1)?,
                });
            }
        }
    } else {
        expect_discriminator(data, DYNAMIC_TICK_ARRAY_DISCRIMINATOR)?;
        // start_tick_index (4), whirlpool (32), tick_bitmap (16), then 88 Borsh DynamicTick
        // values: a tag byte, followed by 112 bytes of data when the tag is 1 (Initialized).
        let mut offset = 8 + 4 + 32 + 16;
        for index in 0..TICK_ARRAY_SIZE {
            match u8_at(data, offset)? {
                0 => offset += 1,
                1 => {
                    ticks.push(TickLiquidity {
                        tick: start + index * spacing,
                        liquidity_net: i128_at(data, offset + 1)?,
                    });
                    offset += 1 + DYNAMIC_TICK_DATA_LEN;
                }
                _ => return Err(DecodeError::Invalid("dynamic tick tag")),
            }
        }
    }
    Ok((start, ticks))
}

impl Whirlpool {
    /// Start ticks of the array holding the current tick and `each_side` arrays on both sides.
    pub fn tick_array_starts(&self, each_side: i32) -> Vec<i32> {
        let span = TICK_ARRAY_SIZE * i32::from(self.tick_spacing);
        let current = self.tick_current_index.div_euclid(span) * span;
        (-each_side..=each_side)
            .map(|offset| current + offset * span)
            .collect()
    }

    /// The pool ready to simulate, from its decoded tick arrays. `arrays` holds each array's
    /// start tick and initialized ticks; the known range spans the fetched arrays.
    pub fn concentrated(
        &self,
        arrays: &[(i32, Vec<crate::concentrated::TickLiquidity>)],
    ) -> crate::concentrated::ConcentratedPool {
        let span = TICK_ARRAY_SIZE * i32::from(self.tick_spacing);
        let low = arrays
            .iter()
            .map(|(start, _)| *start)
            .min()
            .unwrap_or(self.tick_current_index);
        let high = arrays
            .iter()
            .map(|(start, _)| *start + span)
            .max()
            .unwrap_or(self.tick_current_index);
        crate::concentrated::ConcentratedPool {
            sqrt_price: crate::math::sqrt_price_from_x64(self.sqrt_price_x64),
            tick_current: self.tick_current_index,
            liquidity: self.liquidity,
            fee_rate: self.fee_fraction(),
            ticks: arrays
                .iter()
                .flat_map(|(_, ticks)| ticks.iter().copied())
                .collect(),
            known_range: (low, high),
        }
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
    fn decodes_the_recorded_tick_arrays() {
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let pool = Whirlpool::decode(&fixture::account(&json, "/pool_data")).expect("pool");
        let arrays = json["tick_arrays"].as_array().expect("arrays");
        let mut net: i128 = 0;
        let mut initialized = 0;
        for (index, array) in arrays.iter().enumerate() {
            if array["data"].is_null() {
                continue;
            }
            let data = fixture::account(&json, &format!("/tick_arrays/{index}/data"));
            let (start, ticks) = decode_tick_array(&data, pool.tick_spacing).expect("tick array");
            assert_eq!(
                i64::from(start),
                array["start_tick_index"].as_i64().expect("start")
            );
            for tick in &ticks {
                assert_eq!((tick.tick - start) % i32::from(pool.tick_spacing), 0);
            }
            initialized += ticks.len();
            net += ticks.iter().map(|tick| tick.liquidity_net).sum::<i128>();
        }
        assert!(initialized > 10, "a busy pool has many initialized ticks");
        // Liquidity added below the price is removed above it, so the nets across the fetched
        // range stay well inside the total liquidity scale.
        assert!(net.unsigned_abs() < pool.liquidity * 1000);
    }

    #[test]
    fn decodes_a_dynamic_tick_array() {
        let mut data = DYNAMIC_TICK_ARRAY_DISCRIMINATOR.to_vec();
        data.extend((-704_i32).to_le_bytes());
        data.extend([0_u8; 32 + 16]);
        for index in 0..TICK_ARRAY_SIZE {
            if index == 3 {
                data.push(1);
                let mut tick = [0_u8; DYNAMIC_TICK_DATA_LEN];
                tick[..16].copy_from_slice(&(-5_000_i128).to_le_bytes());
                data.extend(tick);
            } else {
                data.push(0);
            }
        }
        let (start, ticks) = decode_tick_array(&data, 8).expect("dynamic");
        assert_eq!(start, -704);
        assert_eq!(
            ticks,
            vec![crate::concentrated::TickLiquidity {
                tick: -680,
                liquidity_net: -5_000
            }]
        );
    }

    #[test]
    fn simulated_sells_match_the_recorded_direct_jupiter_quotes() {
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let pool = Whirlpool::decode(&fixture::account(&json, "/pool_data")).expect("pool");
        let arrays: Vec<_> = json["tick_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .enumerate()
            .filter(|(_, array)| !array["data"].is_null())
            .map(|(index, _)| {
                decode_tick_array(
                    &fixture::account(&json, &format!("/tick_arrays/{index}/data")),
                    pool.tick_spacing,
                )
                .expect("array")
            })
            .collect();
        let simulated = pool.concentrated(&arrays);
        for quote in json["quotes"].as_array().expect("quotes") {
            let amount_in: f64 = quote["amount_in"]
                .as_str()
                .expect("in")
                .parse()
                .expect("number");
            let expected: f64 = quote["amount_out"]
                .as_str()
                .expect("out")
                .parse()
                .expect("number");
            // SOL is token A, so selling it is a to b.
            let result = simulated.sell(amount_in, true);
            let error_bps = (result.amount_out - expected).abs() / expected * 10_000.0;
            println!(
                "{amount_in} lamports: simulated {} against {expected}, {error_bps:.2} bps",
                result.amount_out
            );
            assert!(!result.exhausted_known_range);
            assert!(error_bps < 0.5, "{amount_in}: {error_bps:.2} bps");
        }
    }

    #[test]
    fn tick_array_starts_match_the_recorded_arrays() {
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let pool = Whirlpool::decode(&fixture::account(&json, "/pool_data")).expect("pool");
        let recorded: Vec<i64> = json["tick_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .map(|array| array["start_tick_index"].as_i64().expect("start"))
            .collect();
        let starts: Vec<i64> = pool
            .tick_array_starts(6)
            .into_iter()
            .map(i64::from)
            .collect();
        assert_eq!(starts, recorded);
        // Negative ticks round down, not toward zero.
        let mut negative = pool.clone();
        negative.tick_current_index = -1;
        assert_eq!(negative.tick_array_starts(0), vec![-352]);
    }

    #[test]
    fn tick_array_addresses_match_orca_and_the_recorded_accounts() {
        use std::str::FromStr;
        // The vector in Orca's own SDK test.
        let whirlpool =
            solana_pubkey::Pubkey::from_str("2kJmUjxWBwL2NGPBV2PiA5hWtmLCqcKY6reQgkrPtaeS")
                .expect("key");
        assert_eq!(
            tick_array_address(&whirlpool, 0).to_string(),
            "8PhPzk7n4wU98Z6XCbVtPai2LtXSxYnfjkmgWuoAU8Zy"
        );
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let pool =
            solana_pubkey::Pubkey::from_str(json["pool"].as_str().expect("pool")).expect("key");
        for array in json["tick_arrays"].as_array().expect("arrays") {
            let start = array["start_tick_index"].as_i64().expect("start") as i32;
            assert_eq!(
                tick_array_address(&pool, start).to_string(),
                array["address"].as_str().expect("address")
            );
        }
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
