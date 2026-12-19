//! One entry point for every supported pool program: which accounts to fetch, then a sell.

use crate::bytes::DecodeError;
use crate::concentrated::{ConcentratedPool, SellResult};
use crate::dlmm::{DlmmPool, LbPair};
use crate::raydium_clmm::PoolState;
use crate::whirlpool::Whirlpool;
use solana_pubkey::Pubkey;

/// Arrays fetched on each side of the price. Enough for sells far past the sampled sizes on the
/// tracked pools; a sell that runs past them reports it.
pub const ARRAYS_EACH_SIDE: i32 = 6;

/// A supported pool program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    Whirlpool,
    RaydiumClmm,
    MeteoraDlmm,
    PumpSwap,
}

impl Program {
    /// The program from an account's owner, when it is one this crate decodes.
    pub fn from_owner(owner: &Pubkey) -> Option<Self> {
        [
            (crate::whirlpool::PROGRAM_ID, Self::Whirlpool),
            (crate::raydium_clmm::PROGRAM_ID, Self::RaydiumClmm),
            (crate::dlmm::PROGRAM_ID, Self::MeteoraDlmm),
            (crate::pumpswap::PROGRAM_ID, Self::PumpSwap),
        ]
        .into_iter()
        .find(|(id, _)| id == owner)
        .map(|(_, program)| program)
    }
}

/// The extra accounts a pool needs, in the order `build` expects them.
pub fn plan(program: Program, pool: &Pubkey, data: &[u8]) -> Result<Vec<Pubkey>, DecodeError> {
    Ok(match program {
        Program::Whirlpool => {
            let state = Whirlpool::decode(data)?;
            state
                .tick_array_starts(ARRAYS_EACH_SIDE)
                .into_iter()
                .map(|start| crate::whirlpool::tick_array_address(pool, start))
                .collect()
        }
        Program::RaydiumClmm => {
            let state = PoolState::decode(data)?;
            let mut accounts = vec![Pubkey::new_from_array(state.amm_config)];
            accounts.extend(
                state
                    .tick_array_starts(ARRAYS_EACH_SIDE)
                    .into_iter()
                    .map(|start| crate::raydium_clmm::tick_array_address(pool, start)),
            );
            accounts
        }
        Program::MeteoraDlmm => {
            let state = LbPair::decode(data)?;
            state
                .bin_array_indexes(ARRAYS_EACH_SIDE)
                .into_iter()
                .map(|index| crate::dlmm::bin_array_address(pool, i64::from(index)))
                .collect()
        }
        Program::PumpSwap => {
            let state = crate::pumpswap::Pool::decode(data)?;
            vec![
                Pubkey::new_from_array(state.base_vault),
                Pubkey::new_from_array(state.quote_vault),
                Pubkey::new_from_array(state.base_mint),
                crate::pumpswap::fee_config_address(),
            ]
        }
    })
}

/// A decoded pool ready to sell into.
#[derive(Debug, Clone)]
pub enum PoolModel {
    /// Whirlpool or Raydium CLMM, with token A (token 0) and token B (token 1).
    Ticks {
        pool: ConcentratedPool,
        mint_a: [u8; 32],
        mint_b: [u8; 32],
    },
    Bins {
        pool: DlmmPool,
        mint_x: [u8; 32],
        mint_y: [u8; 32],
    },
    /// Sells of the base token only; the quote side is not modelled.
    PumpSwap {
        pool: crate::pumpswap::PumpSwapPool,
        base_mint: [u8; 32],
    },
}

/// Builds the model from the pool account and the accounts `plan` listed, in that order. A missing
/// tick or bin array was never created, so it holds no liquidity.
pub fn build(
    program: Program,
    data: &[u8],
    extras: &[Option<Vec<u8>>],
) -> Result<PoolModel, DecodeError> {
    Ok(match program {
        Program::Whirlpool => {
            let state = Whirlpool::decode(data)?;
            let starts = state.tick_array_starts(ARRAYS_EACH_SIDE);
            let mut arrays = Vec::new();
            for (start, account) in starts.iter().zip(extras) {
                match account {
                    Some(bytes) => arrays.push(crate::whirlpool::decode_tick_array(
                        bytes,
                        state.tick_spacing,
                    )?),
                    None => arrays.push((*start, Vec::new())),
                }
            }
            PoolModel::Ticks {
                pool: state.concentrated(&arrays),
                mint_a: state.token_mint_a,
                mint_b: state.token_mint_b,
            }
        }
        Program::RaydiumClmm => {
            let state = PoolState::decode(data)?;
            let config = extras
                .first()
                .and_then(Option::as_ref)
                .ok_or(DecodeError::Invalid("missing AmmConfig"))?;
            let fee = crate::raydium_clmm::decode_trade_fee_rate(config)?;
            let starts = state.tick_array_starts(ARRAYS_EACH_SIDE);
            let mut arrays = Vec::new();
            for (start, account) in starts.iter().zip(extras.iter().skip(1)) {
                match account {
                    Some(bytes) => arrays.push(crate::raydium_clmm::decode_tick_array(bytes)?),
                    None => arrays.push((*start, Vec::new())),
                }
            }
            PoolModel::Ticks {
                pool: state.concentrated(fee, &arrays),
                mint_a: state.token_mint_0,
                mint_b: state.token_mint_1,
            }
        }
        Program::MeteoraDlmm => {
            let pair = LbPair::decode(data)?;
            let indexes = pair.bin_array_indexes(ARRAYS_EACH_SIDE);
            let mut arrays = Vec::new();
            for (index, account) in indexes.iter().zip(extras) {
                let bins = match account {
                    Some(bytes) => Some(crate::dlmm::decode_bin_array(bytes)?.1),
                    None => None,
                };
                arrays.push((i64::from(*index), bins));
            }
            let (mint_x, mint_y) = (pair.token_x_mint, pair.token_y_mint);
            PoolModel::Bins {
                pool: DlmmPool::new(pair, &arrays),
                mint_x,
                mint_y,
            }
        }
        Program::PumpSwap => {
            let state = crate::pumpswap::Pool::decode(data)?;
            let account = |index: usize, what: &'static str| {
                extras
                    .get(index)
                    .and_then(Option::as_ref)
                    .ok_or(DecodeError::Invalid(what))
            };
            let base = crate::pumpswap::token_amount(account(0, "missing base vault")?)?;
            let quote = crate::pumpswap::token_amount(account(1, "missing quote vault")?)?;
            let supply = crate::pumpswap::mint_supply(account(2, "missing base mint")?)?;
            let config = crate::pumpswap::FeeConfig::decode(account(3, "missing fee config")?)?;
            PoolModel::PumpSwap {
                pool: crate::pumpswap::PumpSwapPool::new(&state, base, quote, supply, &config)?,
                base_mint: state.base_mint,
            }
        }
    })
}

impl PoolModel {
    /// Sells `amount_in` raw units of `mint` at Unix time `now`; None when the pool does not hold it.
    pub fn sell(&self, mint: &[u8; 32], amount_in: f64, now: i64) -> Option<SellResult> {
        match self {
            Self::Ticks {
                pool,
                mint_a,
                mint_b,
            } => (mint == mint_a || mint == mint_b).then(|| pool.sell(amount_in, mint == mint_a)),
            Self::Bins {
                pool,
                mint_x,
                mint_y,
            } => (mint == mint_x || mint == mint_y)
                .then(|| pool.sell(amount_in, mint == mint_x, now)),
            Self::PumpSwap { pool, base_mint } => (mint == base_mint).then(|| SellResult {
                amount_out: pool.sell_base(amount_in),
                amount_in,
                exhausted_known_range: false,
            }),
        }
    }

    /// The fee taken at the current price, as a fraction.
    pub fn fee_rate(&self) -> f64 {
        match self {
            Self::Ticks { pool, .. } => pool.fee_rate,
            Self::Bins { pool, .. } => pool.base_fee_rate(),
            Self::PumpSwap { pool, .. } => pool.fees.total_bps() as f64 / 10_000.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use std::collections::HashMap;
    use std::str::FromStr;

    const SOL: &str = "So11111111111111111111111111111111111111112";

    /// Every account a fixture recorded, by address.
    fn recorded_accounts(
        json: &serde_json::Value,
        list: &str,
        extra: Option<(&str, &str)>,
    ) -> HashMap<String, Vec<u8>> {
        let mut accounts = HashMap::new();
        for (index, item) in json[list].as_array().expect("list").iter().enumerate() {
            if !item["data"].is_null() {
                accounts.insert(
                    item["address"].as_str().expect("address").to_owned(),
                    fixture::account(json, &format!("/{list}/{index}/data")),
                );
            }
        }
        if let Some((key, data)) = extra {
            accounts.insert(
                json[key].as_str().expect("key").to_owned(),
                fixture::account(json, data),
            );
        }
        accounts
    }

    fn check(
        program: Program,
        file: &str,
        pool_key: &str,
        pool_data: &str,
        list: &str,
        extra: Option<(&str, &str)>,
    ) {
        let json = fixture::load(file);
        let pool = Pubkey::from_str(json[pool_key].as_str().expect("pool")).expect("key");
        let owner = Pubkey::from_str(json["program"].as_str().expect("program")).expect("owner");
        assert_eq!(Program::from_owner(&owner), Some(program));
        let data = fixture::account(&json, pool_data);
        let accounts = recorded_accounts(&json, list, extra);
        let needed = plan(program, &pool, &data).expect("plan");
        // Every planned account was recorded, or was recorded as missing.
        let extras: Vec<Option<Vec<u8>>> = needed
            .iter()
            .map(|key| accounts.get(&key.to_string()).cloned())
            .collect();
        assert!(extras.iter().filter(|account| account.is_some()).count() >= needed.len() / 2);
        let model = build(program, &data, &extras).expect("build");
        let sol = Pubkey::from_str(SOL).expect("sol").to_bytes();
        let now = json["block_time"].as_i64().unwrap_or(0);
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
            let result = model.sell(&sol, amount_in, now).expect("pool holds SOL");
            assert!(
                (result.amount_out - expected).abs() / expected * 10_000.0 < 0.5,
                "{file}: {result:?} against {expected}"
            );
        }
        assert!(model.sell(&[7; 32], 1.0, now).is_none());
        assert!(model.fee_rate() > 0.0 && model.fee_rate() < 0.05);
    }

    #[test]
    fn whirlpool_plans_builds_and_sells_as_recorded() {
        check(
            Program::Whirlpool,
            "whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json",
            "pool",
            "/pool_data",
            "tick_arrays",
            None,
        );
    }

    #[test]
    fn raydium_clmm_plans_builds_and_sells_as_recorded() {
        check(
            Program::RaydiumClmm,
            "raydium-clmm-3ucNos4NbumPLZNWztqGHNFFgkHeRMBQAVemeeomsUxv.json",
            "pool",
            "/pool_data",
            "tick_arrays",
            Some(("amm_config", "/amm_config_data")),
        );
    }

    #[test]
    fn dlmm_plans_builds_and_sells_as_recorded() {
        check(
            Program::MeteoraDlmm,
            "dlmm-5rCf1DM8LjKTw4YqhnoLcngyZYeNnQqztScTogYHAS6.json",
            "pair",
            "/pair_data",
            "bin_arrays",
            None,
        );
    }

    #[test]
    fn pumpswap_plans_builds_and_sells_as_recorded() {
        let json = fixture::load("pumpswap-FnHWfV49ywCtGCDTyf34AVN8BiXxcgXUKqLctkrkP1gQ.json");
        let pool = Pubkey::from_str(json["pool"].as_str().expect("pool")).expect("key");
        let owner = Pubkey::from_str(json["program"].as_str().expect("program")).expect("owner");
        assert_eq!(Program::from_owner(&owner), Some(Program::PumpSwap));
        let data = fixture::account(&json, "/pool_data");
        let needed = plan(Program::PumpSwap, &pool, &data).expect("plan");
        let recorded = ["base_vault", "quote_vault", "base_mint", "fee_config"];
        for (key, name) in needed.iter().zip(recorded) {
            assert_eq!(key.to_string(), json[name].as_str().expect("address"));
        }
        let extras: Vec<Option<Vec<u8>>> = recorded
            .iter()
            .map(|name| Some(fixture::account(&json, &format!("/{name}_data"))))
            .collect();
        let model = build(Program::PumpSwap, &data, &extras).expect("build");
        let base = Pubkey::from_str(json["base_mint"].as_str().expect("mint"))
            .expect("key")
            .to_bytes();
        let quote = &json["quotes"][0];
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
        let result = model
            .sell(&base, amount_in, 0)
            .expect("sells the base token");
        assert!((result.amount_out - expected).abs() / expected * 10_000.0 < 0.5);
        assert!((model.fee_rate() - 0.0105).abs() < 1e-12);
    }

    #[test]
    fn unknown_owners_are_not_decoded() {
        assert_eq!(Program::from_owner(&Pubkey::new_from_array([3; 32])), None);
    }
}
