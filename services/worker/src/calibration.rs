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

/// One engine estimate compared with one Jupiter quote, ready to store.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub mint: String,
    pub size_usd: f64,
    pub predicted_exit_usd: f64,
    pub quoted_exit_usd: f64,
    /// Absolute error in basis points of the quote; zero for rejected samples.
    pub error_bps: f64,
    /// Jupiter's first route label.
    pub route_dex: String,
    pub main_pool: Option<MainPool>,
    pub snapshot_age_seconds: f64,
    pub rejection: Option<&'static str>,
}

/// Builds a sample, rejecting it when the quote came too long after the snapshot.
pub fn build_sample(
    mint: &str,
    size_usd: f64,
    predicted_exit_usd: f64,
    quoted_exit_usd: f64,
    route_dex: &str,
    main_pool: Option<MainPool>,
    snapshot_age_seconds: f64,
) -> Sample {
    let rejection = rejection(snapshot_age_seconds);
    let error_bps = if rejection.is_none() && quoted_exit_usd > 0.0 {
        (predicted_exit_usd - quoted_exit_usd).abs() / quoted_exit_usd * 10_000.0
    } else {
        0.0
    };
    Sample {
        mint: mint.to_owned(),
        size_usd,
        predicted_exit_usd,
        quoted_exit_usd,
        error_bps,
        route_dex: route_dex.to_owned(),
        main_pool,
        snapshot_age_seconds,
        rejection,
    }
}

/// Stores one sample. `snapshot_at` and `quote_at` are Unix seconds.
pub async fn persist(
    db: &sqlx::PgPool,
    sample: &Sample,
    snapshot_at: i64,
    quote_at: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO accuracy_samples (mint, size_usd, predicted_exit_usd, quoted_exit_usd, error_bps, snapshot_at, quote_at, size_bucket, dex, snapshot_age_seconds, accepted, rejection_reason, main_pool_address, main_pool_dex) \
         VALUES ($1, $2, $3, $4, $5, to_timestamp($6), to_timestamp($7), $8, $9, $10, $11, $12, $13, $14)",
    )
    .bind(&sample.mint)
    .bind(sample.size_usd)
    .bind(sample.predicted_exit_usd)
    .bind(sample.quoted_exit_usd)
    .bind(sample.error_bps.round() as i32)
    .bind(snapshot_at)
    .bind(quote_at)
    .bind(size_bucket(sample.size_usd))
    .bind(&sample.route_dex)
    .bind(sample.snapshot_age_seconds)
    .bind(sample.rejection.is_none())
    .bind(sample.rejection)
    .bind(sample.main_pool.as_ref().map(|pool| pool.address.as_str()))
    .bind(sample.main_pool.as_ref().map(|pool| pool.dex.as_str()))
    .execute(db)
    .await
    .map(|_| ())
}

/// What one run did and what it spent, logged so the API budget can be watched.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct RunStats {
    pub tokens_tried: usize,
    pub tokens_sampled: usize,
    pub accepted: usize,
    pub rejected: usize,
    pub skipped: usize,
    pub coingecko_calls: u32,
    pub coingecko_cache_hits: u32,
    pub coingecko_rate_limited: u32,
    pub jupiter_calls: u32,
    pub jupiter_rate_limited: u32,
    pub seconds: f64,
}

impl RunStats {
    /// One line with every counter, for the worker log.
    pub fn log_line(&self) -> String {
        format!(
            "calibration: tokens_tried={} tokens_sampled={} accepted={} rejected={} skipped={} coingecko_calls={} coingecko_cache_hits={} coingecko_rate_limited={} jupiter_calls={} jupiter_rate_limited={} seconds={:.1}",
            self.tokens_tried,
            self.tokens_sampled,
            self.accepted,
            self.rejected,
            self.skipped,
            self.coingecko_calls,
            self.coingecko_cache_hits,
            self.coingecko_rate_limited,
            self.jupiter_calls,
            self.jupiter_rate_limited,
            self.seconds
        )
    }
}

/// USDC and USDT: their own exit is the dollar, so sampling them says nothing about the engine.
pub const SKIPPED_MINTS: [&str; 2] = [
    "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
    "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
];

/// Tracked mints to sample this run: never sampled first, then the least recently sampled, so
/// the whole tracked set rotates through over successive runs. Stablecoins are skipped.
pub fn sampling_order(
    tracked: &[String],
    last_sampled: &std::collections::HashMap<String, i64>,
    max_tokens: usize,
) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut queue: Vec<&String> = tracked
        .iter()
        .filter(|mint| !SKIPPED_MINTS.contains(&mint.as_str()) && seen.insert(mint.as_str()))
        .collect();
    // Stable sort keeps the tracked order among ties.
    queue.sort_by_key(|mint| last_sampled.get(mint.as_str()).copied().unwrap_or(i64::MIN));
    queue.into_iter().take(max_tokens).cloned().collect()
}

/// Unix seconds of each mint's latest calibration quote.
pub async fn last_sampled(
    db: &sqlx::PgPool,
) -> Result<std::collections::HashMap<String, i64>, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT mint, EXTRACT(EPOCH FROM MAX(quote_at))::bigint FROM accuracy_samples GROUP BY mint",
    )
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().collect())
}

/// Engine pool snapshots from CoinGecko pools: reserve and 24 hour volume, with the engine's
/// current fixed 30 bps fee and a depth factor of one. Pools without a reserve are dropped.
pub fn engine_pools(pools: &[PoolResource]) -> Vec<cashout_engine::PoolSnapshot> {
    pools
        .iter()
        .filter_map(|pool| {
            Some(cashout_engine::PoolSnapshot {
                reserve_usd: parse_usd(pool.attributes.reserve_in_usd.as_deref())?,
                fee_bps: 30.0,
                effective_depth_factor: 1.0,
                volume_24h_usd: parse_usd(
                    pool.attributes
                        .volume_usd
                        .as_ref()
                        .and_then(|volume| volume.h24.as_deref()),
                )
                .unwrap_or(0.0),
            })
        })
        .collect()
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
    fn sample_error_is_absolute_basis_points_of_the_quote() {
        let pool = Some(MainPool {
            address: "p".to_owned(),
            dex: "orca".to_owned(),
        });
        let under = build_sample("m", 1_000.0, 980.0, 1_000.0, "Whirlpool", pool.clone(), 3.0);
        assert!((under.error_bps - 200.0).abs() < 1e-9);
        assert_eq!(under.rejection, None);
        let over = build_sample(
            "m",
            1_000.0,
            1_010.0,
            1_000.0,
            "Whirlpool",
            pool.clone(),
            3.0,
        );
        assert!((over.error_bps - 100.0).abs() < 1e-9);
        let stale = build_sample("m", 1_000.0, 500.0, 1_000.0, "Whirlpool", pool, 20.0);
        assert_eq!(stale.error_bps, 0.0);
        assert_eq!(stale.rejection, Some(STALE_REASON));
    }

    #[test]
    fn run_log_line_names_every_budget_counter() {
        let stats = RunStats {
            tokens_tried: 4,
            tokens_sampled: 3,
            accepted: 14,
            rejected: 1,
            skipped: 1,
            coingecko_calls: 8,
            coingecko_cache_hits: 0,
            coingecko_rate_limited: 0,
            jupiter_calls: 16,
            jupiter_rate_limited: 1,
            seconds: 41.25,
        };
        assert_eq!(
            stats.log_line(),
            "calibration: tokens_tried=4 tokens_sampled=3 accepted=14 rejected=1 skipped=1 coingecko_calls=8 coingecko_cache_hits=0 coingecko_rate_limited=0 jupiter_calls=16 jupiter_rate_limited=1 seconds=41.2"
        );
    }

    #[test]
    fn sampling_rotates_oldest_first_and_skips_stablecoins() {
        let tracked: Vec<String> = ["a", "b", SKIPPED_MINTS[0], "c", "a", "d"]
            .iter()
            .map(|mint| mint.to_string())
            .collect();
        let last = std::collections::HashMap::from([
            ("a".to_owned(), 300),
            ("b".to_owned(), 100),
            ("d".to_owned(), 200),
        ]);
        assert_eq!(sampling_order(&tracked, &last, 3), vec!["c", "b", "d"]);
        assert_eq!(
            sampling_order(&tracked, &last, 10),
            vec!["c", "b", "d", "a"]
        );
    }

    #[test]
    fn engine_pools_keep_reserve_and_volume_and_drop_blanks() {
        let body = r#"{"data":[
            {"attributes":{"address":"a","reserve_in_usd":"1000.5","volume_usd":{"h24":"250"}}},
            {"attributes":{"address":"b","reserve_in_usd":"20"}},
            {"attributes":{"address":"c","reserve_in_usd":null}}
        ]}"#;
        let pools: PoolEnvelope = serde_json::from_str(body).expect("decode");
        let snapshots = engine_pools(&pools.data);
        assert_eq!(snapshots.len(), 2);
        assert_eq!(snapshots[0].reserve_usd, 1000.5);
        assert_eq!(snapshots[0].volume_24h_usd, 250.0);
        assert_eq!(snapshots[1].volume_24h_usd, 0.0);
        assert_eq!(snapshots[1].fee_bps, 30.0);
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
