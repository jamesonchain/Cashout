//! PumpSwap pools, from idl/pump_amm.json, idl/pump_fees.json and the docs of
//! github.com/pump-fun/pump-public-docs.
//!
//! A sell is constant product on the base vault and the effective quote reserves (the quote vault
//! plus the signed virtual_quote_reserves). The LP, protocol and creator fees each come out of the
//! quote received. Canonical pools, created by Pump's migration, pay fees by market cap tier;
//! other pools pay the flat fees.

use crate::bytes::{DecodeError, expect_discriminator, i128_at, key_at, u32_at, u64_at, u128_at};
use solana_pubkey::Pubkey;

pub const PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("pAMMBay6oceH9fJKBRHGP5D4bD4sWpmSwMn52FMfXEA");
pub const FEE_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
pub const PUMP_PROGRAM_ID: Pubkey =
    solana_pubkey::pubkey!("6EF8rrecthR5Dkzon8Nwu78hRvfCKubJ14M5uBEwF6P");
pub const POOL_DISCRIMINATOR: [u8; 8] = [241, 154, 109, 4, 17, 177, 109, 188];
pub const FEE_CONFIG_DISCRIMINATOR: [u8; 8] = [143, 52, 146, 187, 219, 123, 76, 155];

/// The Pool fields a sell needs (Borsh, after the discriminator).
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    pub creator: [u8; 32],
    pub base_mint: [u8; 32],
    pub quote_mint: [u8; 32],
    pub base_vault: [u8; 32],
    pub quote_vault: [u8; 32],
    /// Signed; pools written before the field existed read it as zero.
    pub virtual_quote_reserves: i128,
}

impl Pool {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        expect_discriminator(data, POOL_DISCRIMINATOR)?;
        Ok(Self {
            // pool_bump (1) and index (2) come first.
            creator: key_at(data, 11)?,
            base_mint: key_at(data, 43)?,
            quote_mint: key_at(data, 75)?,
            base_vault: key_at(data, 139)?,
            quote_vault: key_at(data, 171)?,
            // After lp_supply, coin_creator, is_mayhem_mode and is_cashback_coin.
            virtual_quote_reserves: if data.len() >= 261 {
                i128_at(data, 245)?
            } else {
                0
            },
        })
    }

    /// Canonical pools have the Pump pool authority PDA, seeds "pool-authority" and the base mint
    /// under the Pump program, as their creator.
    pub fn is_canonical(&self) -> bool {
        let authority =
            Pubkey::find_program_address(&[b"pool-authority", &self.base_mint], &PUMP_PROGRAM_ID).0;
        authority.to_bytes() == self.creator
    }
}

/// The FeeConfig address: seeds "fee_config" and the PumpSwap program id, under the fee program.
pub fn fee_config_address() -> Pubkey {
    Pubkey::find_program_address(&[b"fee_config", PROGRAM_ID.as_ref()], &FEE_PROGRAM_ID).0
}

/// LP, protocol and creator fees in basis points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fees {
    pub lp_bps: u64,
    pub protocol_bps: u64,
    pub creator_bps: u64,
}

impl Fees {
    pub fn total_bps(&self) -> u64 {
        self.lp_bps + self.protocol_bps + self.creator_bps
    }
}

/// FeeConfig: bump (1), admin (32), flat_fees, then fee_tiers as a Borsh vector of
/// (market_cap_lamports_threshold u128, fees).
#[derive(Debug, Clone, PartialEq)]
pub struct FeeConfig {
    pub flat: Fees,
    pub tiers: Vec<(u128, Fees)>,
}

fn fees_at(data: &[u8], offset: usize) -> Result<Fees, DecodeError> {
    Ok(Fees {
        lp_bps: u64_at(data, offset)?,
        protocol_bps: u64_at(data, offset + 8)?,
        creator_bps: u64_at(data, offset + 16)?,
    })
}

impl FeeConfig {
    pub fn decode(data: &[u8]) -> Result<Self, DecodeError> {
        expect_discriminator(data, FEE_CONFIG_DISCRIMINATOR)?;
        let flat = fees_at(data, 41)?;
        let count = u32_at(data, 65)? as usize;
        let mut tiers = Vec::with_capacity(count.min(256));
        for index in 0..count {
            let offset = 69 + index * 40;
            tiers.push((u128_at(data, offset)?, fees_at(data, offset + 16)?));
        }
        if tiers.is_empty() {
            return Err(DecodeError::Invalid("fee tiers"));
        }
        Ok(Self { flat, tiers })
    }

    /// pump-fees-math calculate_fee_tier: below the first threshold the first tier, otherwise the
    /// highest tier whose threshold the market cap reaches.
    pub fn tier(&self, market_cap_lamports: u128) -> Fees {
        let first = self.tiers[0];
        if market_cap_lamports < first.0 {
            return first.1;
        }
        self.tiers
            .iter()
            .rev()
            .find(|(threshold, _)| market_cap_lamports >= *threshold)
            .map_or(first.1, |(_, fees)| *fees)
    }
}

/// An SPL token account's amount (offset 64) or a mint's supply (offset 36).
pub fn token_amount(data: &[u8]) -> Result<u64, DecodeError> {
    u64_at(data, 64)
}
pub fn mint_supply(data: &[u8]) -> Result<u64, DecodeError> {
    u64_at(data, 36)
}
/// A mint's decimals: SPL Token and Token 2022 mints keep them at offset 44.
pub fn mint_decimals(data: &[u8]) -> Result<u8, DecodeError> {
    crate::bytes::u8_at(data, 44)
}

/// A pool ready to sell its base token into.
#[derive(Debug, Clone, PartialEq)]
pub struct PumpSwapPool {
    pub base_reserve: f64,
    pub effective_quote_reserve: f64,
    pub fees: Fees,
}

impl PumpSwapPool {
    pub fn new(
        pool: &Pool,
        base_reserve: u64,
        quote_vault: u64,
        base_supply: u64,
        config: &FeeConfig,
    ) -> Result<Self, DecodeError> {
        if base_reserve == 0 {
            return Err(DecodeError::Invalid("empty base reserve"));
        }
        let effective = (i128::from(quote_vault) + pool.virtual_quote_reserves).max(0) as u128;
        let fees = if pool.is_canonical() {
            // poolMarketCap: quote reserve * base supply / base reserve, in lamports.
            config.tier(effective * u128::from(base_supply) / u128::from(base_reserve))
        } else {
            config.flat
        };
        Ok(Self {
            base_reserve: base_reserve as f64,
            effective_quote_reserve: effective as f64,
            fees,
        })
    }

    /// Quote received for selling `base_in` raw base units, after the three fees.
    pub fn sell_base(&self, base_in: f64) -> f64 {
        if base_in <= 0.0 {
            return 0.0;
        }
        let gross = base_in * self.effective_quote_reserve / (self.base_reserve + base_in);
        gross * (1.0 - self.fees.total_bps() as f64 / 10_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    const FIXTURE: &str = "pumpswap-FnHWfV49ywCtGCDTyf34AVN8BiXxcgXUKqLctkrkP1gQ.json";

    fn recorded() -> (serde_json::Value, Pool, PumpSwapPool) {
        let json = fixture::load(FIXTURE);
        let pool = Pool::decode(&fixture::account(&json, "/pool_data")).expect("pool");
        let config =
            FeeConfig::decode(&fixture::account(&json, "/fee_config_data")).expect("fee config");
        let base = token_amount(&fixture::account(&json, "/base_vault_data")).expect("base");
        let quote = token_amount(&fixture::account(&json, "/quote_vault_data")).expect("quote");
        let supply = mint_supply(&fixture::account(&json, "/base_mint_data")).expect("supply");
        let simulated = PumpSwapPool::new(&pool, base, quote, supply, &config).expect("pool");
        (json, pool, simulated)
    }

    #[test]
    fn decodes_the_recorded_pool_and_fee_config() {
        let (json, pool, simulated) = recorded();
        assert_eq!(
            Pubkey::new_from_array(pool.base_vault).to_string(),
            json["base_vault"].as_str().expect("vault")
        );
        assert_eq!(
            fee_config_address().to_string(),
            json["fee_config"].as_str().expect("config")
        );
        assert!(pool.is_canonical());
        // This pool's market cap sits in the 20 + 5 + 80 bps tier.
        assert_eq!(
            simulated.fees,
            Fees {
                lp_bps: 20,
                protocol_bps: 5,
                creator_bps: 80
            }
        );
    }

    #[test]
    fn simulated_sells_match_the_recorded_direct_jupiter_quotes() {
        let (json, _, simulated) = recorded();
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
            let out = simulated.sell_base(amount_in);
            let error_bps = (out - expected).abs() / expected * 10_000.0;
            assert!(
                error_bps < 0.5,
                "{amount_in}: {out} against {expected}, {error_bps:.2} bps"
            );
        }
    }

    #[test]
    fn reads_the_recorded_mint_decimals() {
        let (json, _, _) = recorded();
        // Pump tokens have six decimals.
        assert_eq!(
            mint_decimals(&fixture::account(&json, "/base_mint_data")),
            Ok(6)
        );
    }

    #[test]
    fn tiers_pick_the_highest_reached_threshold() {
        let fees = |creator| Fees {
            lp_bps: 20,
            protocol_bps: 5,
            creator_bps: creator,
        };
        let config = FeeConfig {
            flat: fees(0),
            tiers: vec![(100, fees(95)), (200, fees(90)), (400, fees(80))],
        };
        assert_eq!(config.tier(50).creator_bps, 95);
        assert_eq!(config.tier(200).creator_bps, 90);
        assert_eq!(config.tier(399).creator_bps, 90);
        assert_eq!(config.tier(10_000).creator_bps, 80);
    }
}
