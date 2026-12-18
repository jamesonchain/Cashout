//! Meteora DLMM accounts and sells, from idls/dlmm.json and commons/src (quote.rs and the
//! lb_pair and bin extensions) of github.com/MeteoraAg/dlmm-sdk.
//!
//! Liquidity sits in bins with a fixed price each. A sell empties bins one at a time away from the
//! active bin. The fee is a base fee plus a variable fee that grows with every bin crossed.
//! Not modelled: resting limit orders inside bins, which only add output, so the result errs low.

use crate::bytes::{
    DecodeError, expect_discriminator, i32_at, i64_at, key_at, u8_at, u16_at, u32_at, u64_at,
    u128_at,
};
use std::collections::BTreeMap;

/// The DLMM program on mainnet.
pub const PROGRAM_ID: solana_pubkey::Pubkey =
    solana_pubkey::pubkey!("LBUZKhRxPF3XUpBCjp4YzTKgLccjZhTSDM9YuVaPwxo");
/// LbPair and BinArray discriminators from idls/dlmm.json.
pub const LB_PAIR_DISCRIMINATOR: [u8; 8] = [33, 11, 49, 98, 181, 101, 177, 13];
pub const BIN_ARRAY_DISCRIMINATOR: [u8; 8] = [92, 142, 92, 220, 5, 148, 70, 181];
/// MAX_BIN_PER_ARRAY.
pub const BINS_PER_ARRAY: i32 = 70;
/// Bin size: amounts, price, supply, limit order fields and fee growth (see the IDL).
const BIN_LEN: usize = 144;
/// index (8), version (1), padding (7), lb_pair (32) after the discriminator.
const BINS_OFFSET: usize = 8 + 8 + 8 + 32;
const BASIS_POINT_MAX: f64 = 10_000.0;
/// FEE_PRECISION and MAX_FEE_RATE in commons/src/constants.rs.
const FEE_PRECISION: f64 = 1_000_000_000.0;
const MAX_FEE_RATE: f64 = 100_000_000.0;

/// The pair fields a sell needs, at the offsets of the repr(C) LbPair after the discriminator.
#[derive(Debug, Clone, PartialEq)]
pub struct LbPair {
    pub base_factor: u16,
    pub filter_period: u16,
    pub decay_period: u16,
    pub reduction_factor: u16,
    pub variable_fee_control: u32,
    pub max_volatility_accumulator: u32,
    pub base_fee_power_factor: u8,
    /// 0: fee on the input; 1: fee always in token Y.
    pub collect_fee_mode: u8,
    pub volatility_accumulator: u32,
    pub volatility_reference: u32,
    pub index_reference: i32,
    pub last_update_timestamp: i64,
    pub active_id: i32,
    pub bin_step: u16,
    pub token_x_mint: [u8; 32],
    pub token_y_mint: [u8; 32],
}

impl LbPair {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        expect_discriminator(data, LB_PAIR_DISCRIMINATOR)?;
        let pair = Self {
            base_factor: u16_at(data, 8)?,
            filter_period: u16_at(data, 10)?,
            decay_period: u16_at(data, 12)?,
            reduction_factor: u16_at(data, 14)?,
            variable_fee_control: u32_at(data, 16)?,
            max_volatility_accumulator: u32_at(data, 20)?,
            base_fee_power_factor: u8_at(data, 34)?,
            collect_fee_mode: u8_at(data, 36)?,
            volatility_accumulator: u32_at(data, 40)?,
            volatility_reference: u32_at(data, 44)?,
            index_reference: i32_at(data, 48)?,
            last_update_timestamp: i64_at(data, 56)?,
            active_id: i32_at(data, 76)?,
            bin_step: u16_at(data, 80)?,
            token_x_mint: key_at(data, 88)?,
            token_y_mint: key_at(data, 120)?,
        };
        if pair.bin_step == 0 {
            return Err(DecodeError::Invalid("bin step"));
        }
        Ok(pair)
    }

    /// get_base_fee: base_factor * bin_step * 10 * 10^power, in FEE_PRECISION units.
    fn base_fee(&self) -> f64 {
        f64::from(self.base_factor)
            * f64::from(self.bin_step)
            * 10.0
            * 10_f64.powi(i32::from(self.base_fee_power_factor))
    }

    /// compute_variable_fee: ceil(control * (accumulator * bin_step)^2 / 1e11).
    fn variable_fee(&self, volatility_accumulator: f64) -> f64 {
        if self.variable_fee_control == 0 {
            return 0.0;
        }
        let square = (volatility_accumulator * f64::from(self.bin_step)).powi(2);
        (f64::from(self.variable_fee_control) * square / 100_000_000_000.0).ceil()
    }

    /// Bin array index holding a bin: floor(bin_id / 70).
    pub fn bin_array_index(bin_id: i32) -> i32 {
        bin_id.div_euclid(BINS_PER_ARRAY)
    }

    /// Indexes of the array holding the active bin and `each_side` arrays on both sides.
    pub fn bin_array_indexes(&self, each_side: i32) -> Vec<i32> {
        let active = Self::bin_array_index(self.active_id);
        (-each_side..=each_side)
            .map(|offset| active + offset)
            .collect()
    }
}

/// One bin's liquidity and its Q64.64 price (zero when the program has not stored it yet).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bin {
    pub amount_x: u64,
    pub amount_y: u64,
    pub price_x64: u128,
}

/// The bins of one BinArray, keyed by bin id.
pub fn decode_bin_array(data: &[u8]) -> Result<(i64, Vec<(i32, Bin)>), DecodeError> {
    expect_discriminator(data, BIN_ARRAY_DISCRIMINATOR)?;
    let index = i64_at(data, 8)?;
    let first =
        i32::try_from(index).map_err(|_| DecodeError::Invalid("bin array index"))? * BINS_PER_ARRAY;
    let mut bins = Vec::with_capacity(BINS_PER_ARRAY as usize);
    for position in 0..BINS_PER_ARRAY as usize {
        let offset = BINS_OFFSET + position * BIN_LEN;
        bins.push((
            first + position as i32,
            Bin {
                amount_x: u64_at(data, offset)?,
                amount_y: u64_at(data, offset + 8)?,
                price_x64: u128_at(data, offset + 16)?,
            },
        ));
    }
    Ok((index, bins))
}

/// The bin array address: seeds "bin_array", the pair and the index as eight little endian bytes.
pub fn bin_array_address(pair: &solana_pubkey::Pubkey, index: i64) -> solana_pubkey::Pubkey {
    solana_pubkey::Pubkey::find_program_address(
        &[b"bin_array", pair.as_ref(), &index.to_le_bytes()],
        &PROGRAM_ID,
    )
    .0
}

/// A fetched bin array: its index and bins, or None when the account does not exist.
pub type FetchedBinArray = (i64, Option<Vec<(i32, Bin)>>);

/// A pair with the bins from its fetched arrays.
#[derive(Debug, Clone)]
pub struct DlmmPool {
    pub pair: LbPair,
    pub bins: BTreeMap<i32, Bin>,
    /// The bin ids the fetched arrays cover; arrays that do not exist hold no liquidity.
    pub known_range: (i32, i32),
}

impl DlmmPool {
    /// `arrays` are the fetched array indexes with their bins, or None when the account does not
    /// exist, which the program treats as holding no liquidity.
    pub fn new(pair: LbPair, arrays: &[FetchedBinArray]) -> Self {
        let low = arrays.iter().map(|(index, _)| *index).min().unwrap_or(0) as i32 * BINS_PER_ARRAY;
        let high = (arrays.iter().map(|(index, _)| *index).max().unwrap_or(0) as i32 + 1)
            * BINS_PER_ARRAY
            - 1;
        let bins = arrays
            .iter()
            .filter_map(|(_, bins)| bins.as_ref())
            .flatten()
            .copied()
            .collect();
        Self {
            pair,
            bins,
            known_range: (low, high),
        }
    }

    /// The base fee as a fraction; the variable fee comes on top during a swap.
    pub fn base_fee_rate(&self) -> f64 {
        self.pair.base_fee().min(MAX_FEE_RATE) / FEE_PRECISION
    }

    fn price(&self, bin_id: i32, bin: &Bin) -> f64 {
        if bin.price_x64 != 0 {
            crate::math::sqrt_price_from_x64(bin.price_x64)
        } else {
            (1.0 + f64::from(self.pair.bin_step) / BASIS_POINT_MAX).powi(bin_id)
        }
    }

    /// Sells `amount_in` raw units of X (`swap_for_y`) or Y at Unix time `now`, as quote_exact_in.
    pub fn sell(
        &self,
        amount_in: f64,
        swap_for_y: bool,
        now: i64,
    ) -> crate::concentrated::SellResult {
        let pair = &self.pair;
        // update_references.
        let mut index_reference = pair.index_reference;
        let mut volatility_reference = f64::from(pair.volatility_reference);
        let elapsed = now - pair.last_update_timestamp;
        if elapsed >= i64::from(pair.filter_period) {
            index_reference = pair.active_id;
            volatility_reference = if elapsed < i64::from(pair.decay_period) {
                (f64::from(pair.volatility_accumulator) * f64::from(pair.reduction_factor)
                    / BASIS_POINT_MAX)
                    .floor()
            } else {
                0.0
            };
        }
        let fee_on_input = pair.collect_fee_mode != 1 || !swap_for_y;
        let mut active = pair.active_id;
        let mut left = amount_in;
        let mut out = 0.0;
        while left > 0.0 {
            if active < self.known_range.0 || active > self.known_range.1 {
                return crate::concentrated::SellResult {
                    amount_out: out,
                    amount_in,
                    exhausted_known_range: true,
                };
            }
            if let Some(bin) = self.bins.get(&active) {
                let max_out = if swap_for_y {
                    bin.amount_y
                } else {
                    bin.amount_x
                } as f64;
                if max_out > 0.0 {
                    // update_volatility_accumulator, then the capped total fee rate.
                    let delta = f64::from((index_reference - active).unsigned_abs());
                    let accumulator = (volatility_reference + delta * BASIS_POINT_MAX)
                        .min(f64::from(pair.max_volatility_accumulator));
                    let rate = (pair.base_fee() + pair.variable_fee(accumulator)).min(MAX_FEE_RATE)
                        / FEE_PRECISION;
                    let price = self.price(active, bin);
                    let net = if fee_on_input {
                        left * (1.0 - rate)
                    } else {
                        left
                    };
                    let needed = if swap_for_y {
                        max_out / price
                    } else {
                        max_out * price
                    };
                    if net >= needed {
                        let gross_out = max_out;
                        out += if fee_on_input {
                            gross_out
                        } else {
                            gross_out * (1.0 - rate)
                        };
                        left -= if fee_on_input {
                            needed / (1.0 - rate)
                        } else {
                            needed
                        };
                    } else {
                        let gross_out = if swap_for_y { net * price } else { net / price };
                        out += if fee_on_input {
                            gross_out
                        } else {
                            gross_out * (1.0 - rate)
                        };
                        left = 0.0;
                    }
                }
            }
            if left > 0.0 {
                active += if swap_for_y { -1 } else { 1 };
            }
        }
        crate::concentrated::SellResult {
            amount_out: out,
            amount_in,
            exhausted_known_range: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use std::str::FromStr;

    const FIXTURE: &str = "dlmm-5rCf1DM8LjKTw4YqhnoLcngyZYeNnQqztScTogYHAS6.json";
    const SOL: &str = "So11111111111111111111111111111111111111112";

    fn recorded() -> (serde_json::Value, DlmmPool) {
        let json = fixture::load(FIXTURE);
        let pair = LbPair::decode(&fixture::account(&json, "/pair_data")).expect("pair");
        let arrays: Vec<_> = json["bin_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .enumerate()
            .map(|(position, array)| {
                let index = array["index"].as_i64().expect("index");
                let bins = (!array["data"].is_null()).then(|| {
                    let (decoded, bins) = decode_bin_array(&fixture::account(
                        &json,
                        &format!("/bin_arrays/{position}/data"),
                    ))
                    .expect("bins");
                    assert_eq!(decoded, index);
                    bins
                });
                (index, bins)
            })
            .collect();
        (json, DlmmPool::new(pair, &arrays))
    }

    #[test]
    fn decodes_the_recorded_pair_and_bins() {
        let (json, pool) = recorded();
        assert_eq!(
            solana_pubkey::Pubkey::new_from_array(pool.pair.token_x_mint).to_string(),
            SOL
        );
        assert_eq!(pool.pair.bin_step, 4);
        let key =
            solana_pubkey::Pubkey::from_str(json["pair"].as_str().expect("pair")).expect("key");
        for array in json["bin_arrays"].as_array().expect("arrays") {
            assert_eq!(
                bin_array_address(&key, array["index"].as_i64().expect("index")).to_string(),
                array["address"].as_str().expect("address")
            );
        }
        let indexes: Vec<i64> = pool
            .pair
            .bin_array_indexes(6)
            .into_iter()
            .map(i64::from)
            .collect();
        let recorded: Vec<i64> = json["bin_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .map(|array| array["index"].as_i64().expect("index"))
            .collect();
        assert_eq!(indexes, recorded);
        // Stored bin prices agree with (1 + bin_step / 10000)^id.
        let (id, bin) = pool
            .bins
            .iter()
            .find(|(_, bin)| bin.price_x64 != 0)
            .expect("a priced bin");
        let computed = (1.0 + 4.0 / 10_000.0_f64).powi(*id);
        assert!((crate::math::sqrt_price_from_x64(bin.price_x64) / computed - 1.0).abs() < 1e-9);
    }

    fn one_bin_pool(collect_fee_mode: u8, last_update_timestamp: i64) -> DlmmPool {
        let pair = LbPair {
            base_factor: 10_000,
            filter_period: 30,
            decay_period: 600,
            reduction_factor: 5_000,
            variable_fee_control: 120_000,
            max_volatility_accumulator: 300_000,
            base_fee_power_factor: 0,
            collect_fee_mode,
            volatility_accumulator: 40_000,
            volatility_reference: 0,
            index_reference: 7,
            last_update_timestamp,
            active_id: 0,
            bin_step: 4,
            token_x_mint: [0; 32],
            token_y_mint: [0; 32],
        };
        let bin = Bin {
            amount_x: 0,
            amount_y: 1_000_000_000,
            price_x64: 1 << 64,
        };
        DlmmPool::new(pair, &[(0, Some(vec![(0, bin)]))])
    }

    #[test]
    fn fee_on_y_comes_out_of_the_output_when_selling_x() {
        let now = 10_000;
        // Out of the decay window, so the reference resets and the variable fee starts at zero:
        // only the base fee of 10_000 * 4 * 10 / 1e9 = 0.04 percent applies.
        let on_input = one_bin_pool(0, now - 1_000).sell(1_000_000.0, true, now);
        let on_output = one_bin_pool(1, now - 1_000).sell(1_000_000.0, true, now);
        assert!((on_input.amount_out - 1_000_000.0 * (1.0 - 0.0004)).abs() < 1e-6);
        assert!((on_output.amount_out - 1_000_000.0 * (1.0 - 0.0004)).abs() < 1e-6);
    }

    #[test]
    fn a_recent_swap_keeps_part_of_the_variable_fee() {
        let now = 10_000;
        // Inside the decay window: reference = 40_000 * 0.5 = 20_000 and the index reference
        // moves to the active bin, so the fee is base + ceil(120_000 * (20_000 * 4)^2 / 1e11).
        let pool = one_bin_pool(0, now - 100);
        let variable = (120_000.0_f64 * (20_000.0_f64 * 4.0).powi(2) / 1e11).ceil();
        let rate = (400_000.0 + variable) / 1e9;
        let result = pool.sell(1_000_000.0, true, now);
        assert!((result.amount_out - 1_000_000.0 * (1.0 - rate)).abs() < 1e-6);
        // A high frequency follow up inside the filter period keeps the old index reference.
        let fast = one_bin_pool(0, now - 10).sell(1_000_000.0, true, now);
        assert!(fast.amount_out < result.amount_out);
    }

    #[test]
    fn simulated_sells_match_the_recorded_direct_jupiter_quotes() {
        let (json, pool) = recorded();
        let now = json["block_time"].as_i64().expect("block time");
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
            // SOL is token X, so selling it is swap for Y.
            let result = pool.sell(amount_in, true, now);
            let error_bps = (result.amount_out - expected).abs() / expected * 10_000.0;
            println!(
                "{amount_in} lamports: simulated {} against {expected}, {error_bps:.2} bps",
                result.amount_out
            );
            assert!(!result.exhausted_known_range);
            assert!(error_bps < 0.5, "{amount_in}: {error_bps:.2} bps");
        }
    }
}
