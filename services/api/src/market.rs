//! Pure market logic for the token exit response: risk flags, pool summaries, trades
//! and address classification. Thresholds are documented in docs/METHODOLOGY.md.

use chrono::{DateTime, Utc};
use serde::Serialize;

/// Total indexed liquidity below this is a thin market.
pub const THIN_POOL_USD: f64 = 50_000.0;
/// One pool holding at least this share of indexed liquidity is single pool dependence.
pub const SINGLE_POOL_SHARE_PCT: f64 = 80.0;
/// 24 hour volume above this multiple of liquidity is churn.
pub const CHURN_VOLUME_MULTIPLE: f64 = 5.0;
/// The deepest pool younger than this is a young pool.
pub const YOUNG_POOL_HOURS: i64 = 72;
/// Top ten holders above this share is holder concentration.
pub const HOLDER_CONCENTRATION_PCT: f64 = 50.0;

#[derive(Debug, Clone, PartialEq)]
pub struct PoolFacts {
    pub address: String,
    pub dex: String,
    pub pair: String,
    pub liquidity_usd: f64,
    pub volume_24h_usd: f64,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PoolSummary {
    pub pool_address: String,
    pub dex: String,
    pub pair: String,
    pub liquidity_usd: f64,
    pub volume_24h_usd: f64,
    pub depth_share_pct: f64,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flags {
    /// `None` when no liquidity event data exists for the token's pools.
    pub lp_removed_24h_pct: Option<f64>,
    pub thin_pool: bool,
    pub single_pool_dependence: bool,
    pub churn: bool,
    pub pool_age_under_3_days: bool,
    /// `None` when CoinGecko returned no holder distribution.
    pub holder_concentration: Option<bool>,
    pub mint_authority_active: bool,
    pub freeze_authority_active: bool,
    pub tokenized_stock: bool,
}

pub struct FlagInputs<'a> {
    pub pools: &'a [PoolFacts],
    pub now: DateTime<Utc>,
    pub top_10_holder_share: Option<f64>,
    pub categories: &'a [String],
    pub mint_authority_active: bool,
    pub freeze_authority_active: bool,
}

pub fn total_liquidity(pools: &[PoolFacts]) -> f64 {
    pools.iter().map(|pool| pool.liquidity_usd.max(0.0)).sum()
}

/// Pools sorted by liquidity, deepest first, with their share of total depth.
pub fn summarize_pools(pools: &[PoolFacts]) -> Vec<PoolSummary> {
    let total = total_liquidity(pools);
    let mut summaries: Vec<PoolSummary> = pools
        .iter()
        .map(|pool| PoolSummary {
            pool_address: pool.address.clone(),
            dex: pool.dex.clone(),
            pair: pool.pair.clone(),
            liquidity_usd: pool.liquidity_usd,
            volume_24h_usd: pool.volume_24h_usd,
            depth_share_pct: if total > 0.0 {
                pool.liquidity_usd.max(0.0) / total * 100.0
            } else {
                0.0
            },
            created_at: pool.created_at.clone(),
        })
        .collect();
    summaries.sort_by(|left, right| right.liquidity_usd.total_cmp(&left.liquidity_usd));
    summaries
}

pub fn compute_flags(input: &FlagInputs<'_>) -> Flags {
    let total = total_liquidity(input.pools);
    let volume = input
        .pools
        .iter()
        .map(|pool| pool.volume_24h_usd.max(0.0))
        .sum::<f64>();
    let deepest = input
        .pools
        .iter()
        .max_by(|left, right| left.liquidity_usd.total_cmp(&right.liquidity_usd));
    let deepest_share = match deepest {
        Some(pool) if total > 0.0 => pool.liquidity_usd.max(0.0) / total * 100.0,
        _ => 0.0,
    };
    let young = deepest
        .and_then(|pool| pool.created_at.as_deref())
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|created| (input.now - created.with_timezone(&Utc)).num_hours() < YOUNG_POOL_HOURS)
        .unwrap_or(false);
    Flags {
        lp_removed_24h_pct: None,
        thin_pool: total < THIN_POOL_USD,
        single_pool_dependence: !input.pools.is_empty() && deepest_share >= SINGLE_POOL_SHARE_PCT,
        churn: total > 0.0 && volume > total * CHURN_VOLUME_MULTIPLE,
        pool_age_under_3_days: young,
        holder_concentration: input
            .top_10_holder_share
            .map(|share| share > HOLDER_CONCENTRATION_PCT),
        mint_authority_active: input.mint_authority_active,
        freeze_authority_active: input.freeze_authority_active,
        tokenized_stock: input
            .categories
            .iter()
            .any(|category| category.to_ascii_lowercase().contains("stock")),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TradeSummary {
    pub tx_hash: String,
    pub kind: String,
    pub volume_usd: Option<f64>,
    /// Price of the requested token in this trade.
    pub price_usd: Option<f64>,
    pub block_timestamp: String,
}

pub struct RawTrade<'a> {
    pub tx_hash: &'a str,
    pub kind: &'a str,
    pub block_timestamp: &'a str,
    pub volume_in_usd: Option<&'a str>,
    pub from_token_address: Option<&'a str>,
    pub price_from_in_usd: Option<&'a str>,
    pub price_to_in_usd: Option<&'a str>,
    pub is_anomalous: bool,
}

fn number(value: Option<&str>) -> Option<f64> {
    value
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|number| number.is_finite())
}

/// Keeps non anomalous trades, newest first as CoinGecko returns them, up to `limit`.
pub fn summarize_trades(mint: &str, trades: &[RawTrade<'_>], limit: usize) -> Vec<TradeSummary> {
    trades
        .iter()
        .filter(|trade| !trade.is_anomalous)
        .take(limit)
        .map(|trade| {
            let token_is_from = trade.from_token_address == Some(mint);
            TradeSummary {
                tx_hash: trade.tx_hash.to_owned(),
                kind: trade.kind.to_owned(),
                volume_usd: number(trade.volume_in_usd),
                price_usd: number(if token_is_from {
                    trade.price_from_in_usd
                } else {
                    trade.price_to_in_usd
                }),
                block_timestamp: trade.block_timestamp.to_owned(),
            }
        })
        .collect()
}

pub const TOKEN_PROGRAM: &str = "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA";
pub const TOKEN_2022_PROGRAM: &str = "TokenzQdBNbLqP5VEhdkAS6EPFLC5PQr2Bkb5mwFxLW";
const MINT_LEN: usize = 82;
const TOKEN_ACCOUNT_LEN: usize = 165;
const ACCOUNT_TYPE_MINT: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AddressKind {
    Token,
    Wallet,
}

/// A token program account of mint size, or a Token 2022 account tagged as a mint, is a
/// token. Anything else, including an account that does not exist yet, is a wallet.
pub fn classify(owner: Option<&str>, data: &[u8]) -> AddressKind {
    match owner {
        Some(TOKEN_PROGRAM) if data.len() == MINT_LEN => AddressKind::Token,
        Some(TOKEN_2022_PROGRAM)
            if data.len() == MINT_LEN
                || (data.len() > TOKEN_ACCOUNT_LEN
                    && data[TOKEN_ACCOUNT_LEN] == ACCOUNT_TYPE_MINT) =>
        {
            AddressKind::Token
        }
        _ => AddressKind::Wallet,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(liquidity: f64, volume: f64, created: Option<&str>) -> PoolFacts {
        PoolFacts {
            address: format!("pool{liquidity}"),
            dex: "raydium".to_owned(),
            pair: "A / SOL".to_owned(),
            liquidity_usd: liquidity,
            volume_24h_usd: volume,
            created_at: created.map(ToOwned::to_owned),
        }
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-08T12:00:00Z")
            .map(|value| value.with_timezone(&Utc))
            .expect("valid time")
    }

    fn inputs<'a>(
        pools: &'a [PoolFacts],
        top10: Option<f64>,
        categories: &'a [String],
    ) -> FlagInputs<'a> {
        FlagInputs {
            pools,
            now: now(),
            top_10_holder_share: top10,
            categories,
            mint_authority_active: false,
            freeze_authority_active: false,
        }
    }

    #[test]
    fn healthy_market_raises_no_flags() {
        let pools = [
            pool(600_000.0, 200_000.0, Some("2025-01-01T00:00:00Z")),
            pool(400_000.0, 100_000.0, None),
        ];
        let flags = compute_flags(&inputs(&pools, Some(20.0), &[]));
        assert!(!flags.thin_pool && !flags.single_pool_dependence && !flags.churn);
        assert!(!flags.pool_age_under_3_days && !flags.tokenized_stock);
        assert_eq!(flags.holder_concentration, Some(false));
        assert_eq!(flags.lp_removed_24h_pct, None);
    }

    #[test]
    fn thin_single_young_churning_market_raises_each_flag() {
        let pools = [
            pool(30_000.0, 400_000.0, Some("2026-12-07T00:00:00Z")),
            pool(2_000.0, 0.0, None),
        ];
        let categories = ["Tokenized Stock".to_owned()];
        let flags = compute_flags(&inputs(&pools, Some(70.0), &categories));
        assert!(flags.thin_pool);
        assert!(flags.single_pool_dependence);
        assert!(flags.churn);
        assert!(flags.pool_age_under_3_days);
        assert_eq!(flags.holder_concentration, Some(true));
        assert!(flags.tokenized_stock);
    }

    #[test]
    fn unknown_holders_are_unknown_not_false() {
        let pools = [pool(100_000.0, 0.0, None)];
        assert_eq!(
            compute_flags(&inputs(&pools, None, &[])).holder_concentration,
            None
        );
    }

    #[test]
    fn pools_sort_deepest_first_with_shares() {
        let summaries = summarize_pools(&[pool(25.0, 0.0, None), pool(75.0, 0.0, None)]);
        assert_eq!(summaries[0].liquidity_usd, 75.0);
        assert!((summaries[0].depth_share_pct - 75.0).abs() < 1e-9);
        assert!((summaries[1].depth_share_pct - 25.0).abs() < 1e-9);
    }

    #[test]
    fn trades_use_the_requested_token_price_and_skip_anomalies() {
        let raw = [
            RawTrade {
                tx_hash: "a",
                kind: "sell",
                block_timestamp: "t1",
                volume_in_usd: Some("10.5"),
                from_token_address: Some("MINT"),
                price_from_in_usd: Some("0.0066"),
                price_to_in_usd: Some("59.98"),
                is_anomalous: false,
            },
            RawTrade {
                tx_hash: "b",
                kind: "buy",
                block_timestamp: "t2",
                volume_in_usd: Some("3"),
                from_token_address: Some("SOL"),
                price_from_in_usd: Some("59.98"),
                price_to_in_usd: Some("0.0067"),
                is_anomalous: true,
            },
            RawTrade {
                tx_hash: "c",
                kind: "buy",
                block_timestamp: "t3",
                volume_in_usd: None,
                from_token_address: Some("SOL"),
                price_from_in_usd: Some("59.98"),
                price_to_in_usd: Some("0.0068"),
                is_anomalous: false,
            },
        ];
        let trades = summarize_trades("MINT", &raw, 20);
        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price_usd, Some(0.0066));
        assert_eq!(trades[1].price_usd, Some(0.0068));
        assert_eq!(trades[1].volume_usd, None);
    }

    #[test]
    fn classifies_mints_and_wallets() {
        assert_eq!(classify(Some(TOKEN_PROGRAM), &[0; 82]), AddressKind::Token);
        assert_eq!(
            classify(Some(TOKEN_PROGRAM), &[0; 165]),
            AddressKind::Wallet
        );
        let mut extended = vec![0; 200];
        extended[165] = 1;
        assert_eq!(
            classify(Some(TOKEN_2022_PROGRAM), &extended),
            AddressKind::Token
        );
        extended[165] = 2;
        assert_eq!(
            classify(Some(TOKEN_2022_PROGRAM), &extended),
            AddressKind::Wallet
        );
        assert_eq!(
            classify(Some("11111111111111111111111111111111"), &[]),
            AddressKind::Wallet
        );
        assert_eq!(classify(None, &[]), AddressKind::Wallet);
    }
}
