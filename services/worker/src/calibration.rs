//! The scheduled accuracy check: engine estimates against real Jupiter quotes.

use crate::cg::{PoolResource, parse_usd};

/// The pool holding the most liquidity: its address and CoinGecko DEX id.
#[derive(Debug, Clone, PartialEq)]
pub struct MainPool {
    pub address: String,
    pub dex: String,
}

/// The pool with the largest USD reserve, or None when no pool reports one.
pub fn main_pool(pools: &[PoolResource]) -> Option<MainPool> {
    pools
        .iter()
        .filter_map(|pool| {
            let reserve = parse_usd(pool.attributes.reserve_in_usd.as_deref())?;
            let address = pool.attributes.address.clone()?;
            Some((
                reserve,
                address,
                pool.dex_id().unwrap_or("unknown").to_owned(),
            ))
        })
        .max_by(|left, right| left.0.total_cmp(&right.0))
        .map(|(_, address, dex)| MainPool { address, dex })
}

/// Sale sizes sampled for every token, in US dollars.
pub const SAMPLE_SIZES_USD: [f64; 5] = [100.0, 1_000.0, 5_000.0, 25_000.0, 100_000.0];

/// Default time between calibration runs: 30 minutes.
pub const DEFAULT_INTERVAL_SECONDS: u64 = 1_800;
/// Runs closer together than this would only spend budget on near duplicate samples.
pub const MIN_INTERVAL_SECONDS: u64 = 300;

/// Seconds between runs from `CALIBRATION_INTERVAL_SECONDS`, never below the floor.
pub fn interval_seconds(raw: Option<&str>) -> u64 {
    raw.and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_INTERVAL_SECONDS)
        .max(MIN_INTERVAL_SECONDS)
}

/// Default tokens sampled per run. Each costs two CoinGecko calls and five Jupiter quotes.
pub const DEFAULT_MAX_TOKENS: usize = 40;

/// Tokens per run from `CALIBRATION_MAX_TOKENS`, at least one.
pub fn max_tokens(raw: Option<&str>) -> usize {
    raw.and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_MAX_TOKENS)
}

/// A quote taken longer than this after the pool snapshot is not comparable.
pub const MAX_SNAPSHOT_AGE_SECONDS: f64 = 15.0;
pub const STALE_REASON: &str = "snapshot_quote_gap_above_15_seconds";

/// None when the sample is accepted, otherwise the rejection reason.
pub fn rejection(snapshot_age_seconds: f64) -> Option<&'static str> {
    (snapshot_age_seconds > MAX_SNAPSHOT_AGE_SECONDS).then_some(STALE_REASON)
}

/// The raw token amount worth `size_usd` at `price_usd`. None when it rounds to zero or does not
/// fit in a u64, which happens at $100,000 for very low priced tokens with nine decimals.
pub fn raw_amount(size_usd: f64, price_usd: f64, decimals: u8) -> Option<u64> {
    if !(price_usd > 0.0 && size_usd > 0.0) {
        return None;
    }
    let raw = (size_usd / price_usd * 10_f64.powi(i32::from(decimals))).floor();
    (raw >= 1.0 && raw < u64::MAX as f64).then_some(raw as u64)
}

/// The scoreboard label for a sample size.
pub fn size_bucket(size_usd: f64) -> &'static str {
    match size_usd.round() as u64 {
        100 => "$100",
        1_000 => "$1,000",
        5_000 => "$5,000",
        10_000 => "$10,000",
        25_000 => "$25,000",
        100_000 => "$100,000",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cg::PoolEnvelope;

    #[test]
    fn main_pool_is_the_deepest_one() {
        let body = r#"{"data":[
            {"attributes":{"address":"small","reserve_in_usd":"900.5"},"relationships":{"dex":{"data":{"id":"pumpswap"}}}},
            {"attributes":{"address":"deep","reserve_in_usd":"125000"},"relationships":{"dex":{"data":{"id":"orca"}}}},
            {"attributes":{"address":"blank","reserve_in_usd":null}}
        ]}"#;
        let pools: PoolEnvelope = serde_json::from_str(body).expect("decode");
        assert_eq!(
            main_pool(&pools.data),
            Some(MainPool {
                address: "deep".to_owned(),
                dex: "orca".to_owned()
            })
        );
        assert_eq!(main_pool(&pools.data[2..]), None);
    }

    #[test]
    fn every_sample_size_has_its_own_bucket() {
        let labels: Vec<_> = SAMPLE_SIZES_USD
            .iter()
            .map(|size| size_bucket(*size))
            .collect();
        assert_eq!(labels, ["$100", "$1,000", "$5,000", "$25,000", "$100,000"]);
        assert_eq!(size_bucket(10_000.0), "$10,000");
        assert_eq!(size_bucket(42.0), "other");
    }

    #[test]
    fn interval_defaults_to_thirty_minutes_and_has_a_floor() {
        assert_eq!(interval_seconds(None), 1_800);
        assert_eq!(interval_seconds(Some("abc")), 1_800);
        assert_eq!(interval_seconds(Some(" 3600 ")), 3_600);
        assert_eq!(interval_seconds(Some("10")), 300);
    }

    #[test]
    fn max_tokens_defaults_to_forty_and_rejects_zero() {
        assert_eq!(max_tokens(None), 40);
        assert_eq!(max_tokens(Some("0")), 40);
        assert_eq!(max_tokens(Some("75")), 75);
    }

    #[test]
    fn quotes_older_than_fifteen_seconds_are_rejected() {
        assert_eq!(rejection(2.5), None);
        assert_eq!(rejection(15.0), None);
        assert_eq!(rejection(15.1), Some(STALE_REASON));
    }

    #[test]
    fn raw_amount_scales_by_decimals_and_refuses_overflow() {
        assert_eq!(raw_amount(1_000.0, 2.0, 6), Some(500_000_000));
        assert_eq!(raw_amount(100_000.0, 0.000_000_01, 9), None);
        assert_eq!(raw_amount(100.0, 0.0, 6), None);
        assert_eq!(raw_amount(0.000_001, 1_000.0, 0), None);
    }
}
