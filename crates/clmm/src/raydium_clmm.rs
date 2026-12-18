//! Raydium CLMM accounts, decoded with the layouts in programs/amm/src/states of
//! github.com/raydium-io/raydium-clmm.
//!
//! Not modelled: resting limit orders at ticks, which only add output when crossed, so the
//! simulation errs low; and the rise of the dynamic fee within one swap, so the fee used is the
//! one in force when the swap starts.

use crate::bytes::{
    DecodeError, expect_discriminator, i32_at, i128_at, key_at, u8_at, u16_at, u32_at, u128_at,
};
use crate::concentrated::{ConcentratedPool, TickLiquidity};

/// The CLMM program on mainnet.
pub const PROGRAM_ID: solana_pubkey::Pubkey =
    solana_pubkey::pubkey!("CAMMCzo5YL8w4VFF8KVHrK22GGUsp5VTaW7grrKgrWqK");
/// sha256("account:PoolState")[..8].
pub const POOL_DISCRIMINATOR: [u8; 8] = [247, 237, 227, 245, 215, 195, 222, 70];
/// sha256("account:AmmConfig")[..8].
pub const AMM_CONFIG_DISCRIMINATOR: [u8; 8] = [218, 244, 33, 104, 203, 203, 43, 111];
/// sha256("account:TickArrayState")[..8].
pub const TICK_ARRAY_DISCRIMINATOR: [u8; 8] = [192, 155, 85, 205, 49, 249, 129, 42];
pub const TICK_ARRAY_SIZE: i32 = 60;
/// TickState::LEN.
const TICK_LEN: usize = 168;
/// Offset of the first tick: discriminator, pool_id (32) and start_tick_index (4).
const TICKS_OFFSET: usize = 8 + 32 + 4;
/// DYNAMIC_FEE_CONTROL_DENOMINATOR and VOLATILITY_ACCUMULATOR_SCALE in pool_fee.rs.
const DYNAMIC_FEE_CONTROL_DENOMINATOR: f64 = 100_000.0;
const VOLATILITY_ACCUMULATOR_SCALE: f64 = 10_000.0;
/// Fee rates are hundredths of a basis point.
const FEE_RATE_DENOMINATOR: f64 = 1_000_000.0;

/// The pool fields a sell simulation needs.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolState {
    pub amm_config: [u8; 32],
    pub token_mint_0: [u8; 32],
    pub token_mint_1: [u8; 32],
    pub tick_spacing: u16,
    pub liquidity: u128,
    pub sqrt_price_x64: u128,
    pub tick_current: i32,
    /// 0: on the input, 1: always token 0, 2: always token 1.
    pub fee_on: u8,
    /// The dynamic fee in force now, in hundredths of a basis point, when the pool has one.
    pub dynamic_fee_rate: Option<u32>,
}

impl PoolState {
    /// Offsets follow the packed struct after the discriminator: bump (1), amm_config, owner,
    /// mints, vaults and observation key (32 each), decimals (2), tick_spacing, liquidity,
    /// sqrt_price_x64, tick_current; status and fee_on at 389 and 390; DynamicFeeInfo at 1096.
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        expect_discriminator(data, POOL_DISCRIMINATOR)?;
        let tick_spacing = u16_at(data, 235)?;
        if tick_spacing == 0 {
            return Err(DecodeError::Invalid("tick spacing"));
        }
        let dynamic = data.get(1096..1176).ok_or(DecodeError::TooShort {
            needed: 1176,
            len: data.len(),
        })?;
        let dynamic_fee_rate =
            dynamic
                .iter()
                .any(|byte| *byte != 0)
                .then(|| -> Result<u32, DecodeError> {
                    // dynamic_fee_control (u32) at +6, volatility_accumulator (u32) at +22.
                    let control = f64::from(u32_at(data, 1096 + 6)?);
                    let accumulator = f64::from(u32_at(data, 1096 + 22)?);
                    let crossed = accumulator * f64::from(tick_spacing);
                    let rate = (control * crossed * crossed
                        / (DYNAMIC_FEE_CONTROL_DENOMINATOR
                            * VOLATILITY_ACCUMULATOR_SCALE
                            * VOLATILITY_ACCUMULATOR_SCALE))
                        .ceil();
                    Ok(rate.min(FEE_RATE_DENOMINATOR) as u32)
                });
        Ok(Self {
            amm_config: key_at(data, 9)?,
            token_mint_0: key_at(data, 73)?,
            token_mint_1: key_at(data, 105)?,
            tick_spacing,
            liquidity: u128_at(data, 237)?,
            sqrt_price_x64: u128_at(data, 253)?,
            tick_current: i32_at(data, 269)?,
            fee_on: u8_at(data, 390)?,
            dynamic_fee_rate: dynamic_fee_rate.transpose()?,
        })
    }

    /// Start ticks of the array holding the current tick and `each_side` arrays on both sides.
    pub fn tick_array_starts(&self, each_side: i32) -> Vec<i32> {
        let span = TICK_ARRAY_SIZE * i32::from(self.tick_spacing);
        let current = self.tick_current.div_euclid(span) * span;
        (-each_side..=each_side)
            .map(|offset| current + offset * span)
            .collect()
    }

    /// The pool ready to simulate. `trade_fee_rate` comes from its AmmConfig.
    pub fn concentrated(
        &self,
        trade_fee_rate: u32,
        arrays: &[(i32, Vec<TickLiquidity>)],
    ) -> ConcentratedPool {
        let span = TICK_ARRAY_SIZE * i32::from(self.tick_spacing);
        let low = arrays
            .iter()
            .map(|(start, _)| *start)
            .min()
            .unwrap_or(self.tick_current);
        let high = arrays
            .iter()
            .map(|(start, _)| *start + span)
            .max()
            .unwrap_or(self.tick_current);
        let fee = (f64::from(trade_fee_rate) + f64::from(self.dynamic_fee_rate.unwrap_or(0)))
            .min(FEE_RATE_DENOMINATOR);
        ConcentratedPool {
            sqrt_price: crate::math::sqrt_price_from_x64(self.sqrt_price_x64),
            tick_current: self.tick_current,
            liquidity: self.liquidity,
            fee_rate: fee / FEE_RATE_DENOMINATOR,
            ticks: arrays
                .iter()
                .flat_map(|(_, ticks)| ticks.iter().copied())
                .collect(),
            known_range: (low, high),
        }
    }
}

/// trade_fee_rate from an AmmConfig: Borsh after the discriminator: bump (1), index (2),
/// owner (32), protocol_fee_rate (4), then trade_fee_rate.
pub fn decode_trade_fee_rate(data: &[u8]) -> Result<u32, DecodeError> {
    expect_discriminator(data, AMM_CONFIG_DISCRIMINATOR)?;
    u32_at(data, 47)
}

/// The initialized ticks in one TickArrayState. A tick is initialized when its
/// liquidity_gross is not zero.
pub fn decode_tick_array(data: &[u8]) -> Result<(i32, Vec<TickLiquidity>), DecodeError> {
    expect_discriminator(data, TICK_ARRAY_DISCRIMINATOR)?;
    let start = i32_at(data, 8 + 32)?;
    let mut ticks = Vec::new();
    for index in 0..TICK_ARRAY_SIZE as usize {
        let offset = TICKS_OFFSET + index * TICK_LEN;
        // tick (4), liquidity_net (16), liquidity_gross (16).
        if u128_at(data, offset + 20)? != 0 {
            ticks.push(TickLiquidity {
                tick: i32_at(data, offset)?,
                liquidity_net: i128_at(data, offset + 4)?,
            });
        }
    }
    Ok((start, ticks))
}

/// The tick array address: seeds "tick_array", the pool and the start tick as four big endian
/// bytes (TickArrayState::key in tick_array.rs).
pub fn tick_array_address(
    pool: &solana_pubkey::Pubkey,
    start_tick_index: i32,
) -> solana_pubkey::Pubkey {
    solana_pubkey::Pubkey::find_program_address(
        &[
            b"tick_array",
            pool.as_ref(),
            &start_tick_index.to_be_bytes(),
        ],
        &PROGRAM_ID,
    )
    .0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use std::str::FromStr;

    const FIXTURE: &str = "raydium-clmm-3ucNos4NbumPLZNWztqGHNFFgkHeRMBQAVemeeomsUxv.json";
    const SOL: &str = "So11111111111111111111111111111111111111112";

    fn recorded() -> (serde_json::Value, PoolState) {
        let json = fixture::load(FIXTURE);
        let pool = PoolState::decode(&fixture::account(&json, "/pool_data")).expect("pool");
        (json, pool)
    }

    fn arrays(json: &serde_json::Value) -> Vec<(i32, Vec<TickLiquidity>)> {
        json["tick_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .enumerate()
            .filter(|(_, array)| !array["data"].is_null())
            .map(|(index, _)| {
                decode_tick_array(&fixture::account(
                    json,
                    &format!("/tick_arrays/{index}/data"),
                ))
                .expect("array")
            })
            .collect()
    }

    #[test]
    fn decodes_the_recorded_pool_and_config() {
        let (json, pool) = recorded();
        assert_eq!(
            solana_pubkey::Pubkey::new_from_array(pool.token_mint_0).to_string(),
            SOL
        );
        assert_eq!(
            solana_pubkey::Pubkey::new_from_array(pool.amm_config).to_string(),
            json["amm_config"].as_str().expect("config")
        );
        assert_eq!(pool.fee_on, 0);
        assert_eq!(pool.dynamic_fee_rate, None);
        let price = crate::math::sqrt_price_from_x64(pool.sqrt_price_x64).powi(2);
        let at_tick = 1.0001_f64.powi(pool.tick_current);
        assert!(price >= at_tick && price < at_tick * 1.0001);
        assert_eq!(
            decode_trade_fee_rate(&fixture::account(&json, "/amm_config_data")),
            Ok(400)
        );
    }

    #[test]
    fn tick_arrays_decode_and_their_addresses_match() {
        let (json, pool) = recorded();
        let key =
            solana_pubkey::Pubkey::from_str(json["pool"].as_str().expect("pool")).expect("key");
        let starts: Vec<i64> = pool
            .tick_array_starts(8)
            .into_iter()
            .map(i64::from)
            .collect();
        let recorded_starts: Vec<i64> = json["tick_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .map(|array| array["start_tick_index"].as_i64().expect("start"))
            .collect();
        assert_eq!(starts, recorded_starts);
        for array in json["tick_arrays"].as_array().expect("arrays") {
            let start = array["start_tick_index"].as_i64().expect("start") as i32;
            assert_eq!(
                tick_array_address(&key, start).to_string(),
                array["address"].as_str().expect("address")
            );
        }
        let decoded = arrays(&json);
        assert!(decoded.iter().map(|(_, ticks)| ticks.len()).sum::<usize>() > 10);
        for (start, ticks) in &decoded {
            for tick in ticks {
                assert!(
                    tick.tick >= *start
                        && tick.tick < start + TICK_ARRAY_SIZE * i32::from(pool.tick_spacing)
                );
            }
        }
    }

    #[test]
    fn simulated_sells_match_the_recorded_direct_jupiter_quotes() {
        let (json, pool) = recorded();
        let fee = decode_trade_fee_rate(&fixture::account(&json, "/amm_config_data")).expect("fee");
        let simulated = pool.concentrated(fee, &arrays(&json));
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
            // SOL is token 0, so selling it is zero for one.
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
    fn dynamic_fee_follows_the_quadratic_formula() {
        let (json, _) = recorded();
        let mut data = fixture::account(&json, "/pool_data");
        // dynamic_fee_control = 50_000 (0.5), volatility_accumulator = 20_000, tick spacing as recorded.
        data[1096 + 6..1096 + 10].copy_from_slice(&50_000_u32.to_le_bytes());
        data[1096 + 22..1096 + 26].copy_from_slice(&20_000_u32.to_le_bytes());
        let pool = PoolState::decode(&data).expect("pool");
        let crossed = 20_000.0 * f64::from(pool.tick_spacing);
        let expected =
            (50_000.0 * crossed * crossed / (100_000.0 * 10_000.0 * 10_000.0)).ceil() as u32;
        assert_eq!(pool.dynamic_fee_rate, Some(expected.min(1_000_000)));
        let simulated = pool.concentrated(400, &[]);
        assert!(
            (simulated.fee_rate
                - f64::from(400 + expected.min(1_000_000)).min(1_000_000.0) / 1_000_000.0)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn refuses_other_accounts() {
        assert_eq!(
            PoolState::decode(&[0_u8; 1544]),
            Err(DecodeError::WrongDiscriminator)
        );
        assert_eq!(
            decode_tick_array(&[0_u8; 64]),
            Err(DecodeError::WrongDiscriminator)
        );
    }
}
