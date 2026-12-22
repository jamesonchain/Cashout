//! The scheduled accuracy check: engine estimates against real Jupiter quotes.

use crate::JupiterClient;
use crate::cg::{CgTransport, NETWORK, PoolEnvelope, PoolResource, TokenEnvelope, parse_usd};
use crate::ingest::{BudgetedClient, IngestError, ResponseCache};
use cashout_clmm::rpc::{AccountCache, RpcLoader};
use std::time::Instant;

/// Quotes are priced in USDT: Jupiter returned TOKEN_NOT_TRADABLE for the USDC mint when the
/// calibration was first run, and USDT is the live dollar route.
pub const OUTPUT_STABLE_MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
const OUTPUT_STABLE_DECIMALS: i32 = 6;
/// Fresh reads still refresh the shared cache for the ingest, under its 15 minute window.
const CACHE_TTL_SECONDS: u64 = 900;

/// What sampling one token produced.
#[derive(Debug)]
pub enum TokenOutcome {
    /// Samples for each size Jupiter quoted, and the Unix second of the snapshot.
    Sampled {
        samples: Vec<(Sample, i64)>,
        snapshot_at: i64,
    },
    Skipped(String),
    /// CoinGecko kept answering 429 through every retry; the run should stop.
    RateLimited,
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or_default()
}

/// Takes a current snapshot of one token's price and pools, then compares the engine's estimate
/// with a Jupiter quote at each sample size.
pub async fn sample_token<T: CgTransport, C: ResponseCache, A: AccountCache>(
    cg: &BudgetedClient<T, C>,
    jupiter: &JupiterClient,
    onchain: Option<&RpcLoader<A>>,
    mint: &str,
) -> TokenOutcome {
    let started = Instant::now();
    let snapshot_at = unix_now();
    let token: TokenEnvelope = match cg
        .get_json_fresh(
            &format!("/onchain/networks/{NETWORK}/tokens/{mint}"),
            CACHE_TTL_SECONDS,
        )
        .await
    {
        Ok(value) => value,
        Err(IngestError::RateLimited) => return TokenOutcome::RateLimited,
        Err(error) => return TokenOutcome::Skipped(format!("token: {error}")),
    };
    let Some(price) =
        parse_usd(token.data.attributes.price_usd.as_deref()).filter(|price| *price > 0.0)
    else {
        return TokenOutcome::Skipped("no positive price".to_owned());
    };
    let pools: PoolEnvelope = match cg
        .get_json_fresh(
            &format!("/onchain/networks/{NETWORK}/tokens/{mint}/pools"),
            CACHE_TTL_SECONDS,
        )
        .await
    {
        Ok(value) => value,
        Err(IngestError::RateLimited) => return TokenOutcome::RateLimited,
        Err(error) => return TokenOutcome::Skipped(format!("pools: {error}")),
    };
    // The baseline is v2: pools that pay out SOL or dollars, each on the constant product curve.
    // The current model simulates up to three concentrated ones on their live accounts.
    let exits = exit_pools(mint, &pools.data);
    let baseline_snapshots = engine_pools(exits.iter().copied());
    let snapshots = match onchain {
        Some(loader) => {
            with_onchain_curves(
                loader,
                mint,
                token.data.attributes.decimals,
                price,
                &exits,
                snapshot_at,
            )
            .await
        }
        None => baseline_snapshots.clone(),
    };
    let mut snapshots = snapshots;
    let mut exit_route = "direct";
    if let Some(loader) = onchain {
        let direct_depth: f64 = snapshots.iter().map(|pool| pool.reserve_usd).sum();
        if let Some(two_hop) = two_hop_snapshot(
            cg,
            loader,
            mint,
            token.data.attributes.decimals,
            price,
            &pools.data,
            direct_depth,
            snapshot_at,
        )
        .await
        {
            exit_route = if snapshots.is_empty() {
                "two_hop"
            } else {
                "direct_and_two_hop"
            };
            snapshots.push(two_hop);
        }
    }
    if snapshots.is_empty() && baseline_snapshots.is_empty() {
        return TokenOutcome::Skipped(
            "no SOL or dollar pool with a reserve and no two hop exit".to_owned(),
        );
    }
    let main = main_pool(exits.iter().copied());
    let mut samples = Vec::new();
    for size in SAMPLE_SIZES_USD {
        let Some(raw) = raw_amount(size, price, token.data.attributes.decimals) else {
            continue;
        };
        let exit_with = |pools: &[cashout_engine::PoolSnapshot]| {
            cashout_engine::estimate(&cashout_engine::ExitInput {
                spot_price_usd: price,
                position_usd: size,
                pools: pools.to_vec(),
                flags: cashout_engine::RiskFlags::default(),
            })
            .exit_usd
        };
        let predicted = exit_with(&snapshots);
        let baseline = exit_with(&baseline_snapshots);
        let Ok(quote) = jupiter.quote(mint, OUTPUT_STABLE_MINT, raw).await else {
            continue;
        };
        let Some(quoted) = quote
            .out_amount
            .parse::<f64>()
            .ok()
            .map(|value| value / 10_f64.powi(OUTPUT_STABLE_DECIMALS))
        else {
            continue;
        };
        let route = quote
            .route_plan
            .first()
            .and_then(|entry| entry.swap_info.label.clone())
            .unwrap_or_else(|| "unknown".to_owned());
        let sample = build_sample(
            mint,
            size,
            predicted,
            quoted,
            &route,
            main.clone(),
            started.elapsed().as_secs_f64(),
        )
        .with_baseline(baseline)
        .with_exit_route(exit_route);
        samples.push((sample, unix_now()));
    }
    TokenOutcome::Sampled {
        samples,
        snapshot_at,
    }
}

/// CoinGecko DEX ids whose pools this worker can read and simulate: Whirlpool, Raydium CLMM,
/// Meteora DLMM and PumpSwap.
const ONCHAIN_DEX_IDS: [&str; 4] = ["orca", "raydium-clmm", "meteora", "pumpswap"];
/// Pools simulated per token, deepest first.
const ONCHAIN_POOLS_PER_TOKEN: usize = 3;
/// Longest wait for one pool's accounts.
const ONCHAIN_LOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);

/// Engine snapshots for the exit pools, with the deepest concentrated ones carrying a curve
/// simulated on their live accounts. A pool that cannot be read keeps the constant product curve,
/// and the reason is logged.
async fn with_onchain_curves<A: AccountCache>(
    loader: &RpcLoader<A>,
    mint: &str,
    decimals: u8,
    price: f64,
    exits: &[&PoolResource],
    now: i64,
) -> Vec<cashout_engine::PoolSnapshot> {
    let mut ranked: Vec<(&PoolResource, cashout_engine::PoolSnapshot)> = exits
        .iter()
        .filter_map(|pool| {
            engine_pools([*pool])
                .pop()
                .map(|snapshot| (*pool, snapshot))
        })
        .collect();
    ranked.sort_by(|left, right| right.1.reserve_usd.total_cmp(&left.1.reserve_usd));
    // Loads run together and each is capped, so the quotes still follow the snapshot within the
    // 15 second rule.
    let chosen: Vec<usize> = ranked
        .iter()
        .enumerate()
        .filter(|(_, (pool, _))| ONCHAIN_DEX_IDS.contains(&pool.dex_id().unwrap_or_default()))
        .map(|(index, _)| index)
        .take(ONCHAIN_POOLS_PER_TOKEN)
        .collect();
    let loads = chosen.iter().map(|index| {
        let pool = ranked[*index].0;
        async move {
            tokio::time::timeout(
                ONCHAIN_LOAD_TIMEOUT,
                crate::onchain::exit_curve(loader, pool, mint, decimals, price, now),
            )
            .await
            .unwrap_or_else(|_| {
                Err(cashout_clmm::rpc::CurveError::Failed(
                    "timed out".to_owned(),
                ))
            })
        }
    });
    let results = futures_util::future::join_all(loads).await;
    let mut dropped = Vec::new();
    for (index, result) in chosen.into_iter().zip(results) {
        let (pool, snapshot) = &mut ranked[index];
        let address = pool.attributes.address.as_deref().unwrap_or("unknown");
        match result {
            Ok(found) => {
                snapshot.exit_curve = Some(std::sync::Arc::new(found.curve));
                snapshot.fee_bps = found.fee_bps;
            }
            // A pool whose accounts hold no usable depth counts as none, whatever CoinGecko lists.
            Err(cashout_clmm::rpc::CurveError::Empty(reason)) => {
                eprintln!("calibration: dropped pool {address}: {reason}");
                dropped.push(index);
            }
            Err(error) => eprintln!(
                "calibration: onchain model for pool {address} failed: {error}; using constant product"
            ),
        }
    }
    ranked
        .into_iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, (_, snapshot))| snapshot)
        .collect()
}

/// A two hop exit as one engine pool: the token's deepest supported pool into another token,
/// then that token's deepest supported pool into SOL, USDC or USDT. Tried only when the first pool
/// is deeper than all the direct exit pools together.
#[allow(clippy::too_many_arguments)]
async fn two_hop_snapshot<T: CgTransport, C: ResponseCache, A: AccountCache>(
    cg: &BudgetedClient<T, C>,
    loader: &RpcLoader<A>,
    mint: &str,
    decimals: u8,
    price: f64,
    pools: &[PoolResource],
    direct_depth: f64,
    now: i64,
) -> Option<cashout_engine::PoolSnapshot> {
    let supported =
        |pool: &PoolResource| ONCHAIN_DEX_IDS.contains(&pool.dex_id().unwrap_or_default());
    let other = |pool: &PoolResource, own: &str| -> Option<String> {
        match (pool.base_mint()?, pool.quote_mint()?) {
            (base, quote) if base == own => Some(quote.to_owned()),
            (base, quote) if quote == own => Some(base.to_owned()),
            _ => None,
        }
    };
    let reserve =
        |pool: &PoolResource| parse_usd(pool.attributes.reserve_in_usd.as_deref()).unwrap_or(0.0);
    let first = pools
        .iter()
        .filter(|pool| !is_exit(mint, pool) && supported(pool) && other(pool, mint).is_some())
        .max_by(|left, right| reserve(left).total_cmp(&reserve(right)))?;
    if reserve(first) <= direct_depth {
        return None;
    }
    let middle = other(first, mint)?;
    let middle_pools: PoolEnvelope = cg
        .get_json_fresh(
            &format!("/onchain/networks/{NETWORK}/tokens/{middle}/pools"),
            CACHE_TTL_SECONDS,
        )
        .await
        .ok()?;
    let second = middle_pools
        .data
        .iter()
        .filter(|pool| is_exit(&middle, pool) && supported(pool) && pool.base_mint().is_some())
        .max_by(|left, right| reserve(left).total_cmp(&reserve(right)))?;
    let found = tokio::time::timeout(
        ONCHAIN_LOAD_TIMEOUT,
        crate::onchain::two_hop_curve(loader, first, second, mint, decimals, price, now),
    )
    .await;
    match found {
        Ok(Ok(curve)) => Some(cashout_engine::PoolSnapshot {
            reserve_usd: reserve(first),
            fee_bps: curve.fee_bps,
            effective_depth_factor: 1.0,
            volume_24h_usd: 0.0,
            exit_curve: Some(std::sync::Arc::new(curve.curve)),
        }),
        Ok(Err(error)) => {
            eprintln!("calibration: two hop exit for {mint} not used: {error}");
            None
        }
        Err(_) => {
            eprintln!("calibration: two hop exit for {mint} timed out");
            None
        }
    }
}

/// The pool holding the most liquidity: its address and CoinGecko DEX id.
#[derive(Debug, Clone, PartialEq)]
pub struct MainPool {
    pub address: String,
    pub dex: String,
}

/// The pool with the largest USD reserve, or None when no pool reports one.
pub fn main_pool<'a>(pools: impl IntoIterator<Item = &'a PoolResource>) -> Option<MainPool> {
    pools
        .into_iter()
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
    /// The model that made `predicted_exit_usd`.
    pub model_version: &'static str,
    /// The previous model's estimate for the same snapshot, and its error against the quote.
    pub baseline_exit_usd: Option<f64>,
    pub baseline_error_bps: Option<f64>,
    /// direct, two_hop or direct_and_two_hop.
    pub exit_route: &'static str,
}

/// The model in use. v1 counted every listed pool as depth; v2 counts only SOL and dollar pairs;
/// v3 also simulates concentrated pools on their live ticks or bins; v4 adds PumpSwap pools on
/// their live reserves and fee tier. From v3 on, the baseline column holds the v2 estimate (exit
/// pairs on the constant product curve) for the same snapshot.
pub const MODEL_VERSION: &str = "v4-onchain-pools";
const BASELINE_MODEL_VERSION: &str = "v1";

impl Sample {
    /// Records how the estimate reached dollars.
    pub fn with_exit_route(mut self, route: &'static str) -> Self {
        self.exit_route = route;
        self
    }

    /// Marks the sample as made by the current model and attaches the previous model's estimate.
    pub fn with_baseline(mut self, baseline_exit_usd: f64) -> Self {
        self.model_version = MODEL_VERSION;
        self.baseline_error_bps =
            (self.rejection.is_none() && self.quoted_exit_usd > 0.0).then(|| {
                (baseline_exit_usd - self.quoted_exit_usd).abs() / self.quoted_exit_usd * 10_000.0
            });
        self.baseline_exit_usd = Some(baseline_exit_usd);
        self
    }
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
        model_version: BASELINE_MODEL_VERSION,
        baseline_exit_usd: None,
        baseline_error_bps: None,
        exit_route: "direct",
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
        "INSERT INTO accuracy_samples (mint, size_usd, predicted_exit_usd, quoted_exit_usd, error_bps, snapshot_at, quote_at, size_bucket, dex, snapshot_age_seconds, accepted, rejection_reason, main_pool_address, main_pool_dex, model_version, baseline_exit_usd, baseline_error_bps, exit_route) \
         VALUES ($1, $2, $3, $4, $5, to_timestamp($6), to_timestamp($7), $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)",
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
    .bind(sample.model_version)
    .bind(sample.baseline_exit_usd)
    .bind(sample.baseline_error_bps.map(|value| value.round() as i32))
    .bind(sample.exit_route)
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
    /// Solana RPC requests for pool accounts.
    pub rpc_calls: u32,
    pub seconds: f64,
}

impl RunStats {
    /// One line with every counter, for the worker log.
    pub fn log_line(&self) -> String {
        format!(
            "calibration: tokens_tried={} tokens_sampled={} accepted={} rejected={} skipped={} coingecko_calls={} coingecko_cache_hits={} coingecko_rate_limited={} jupiter_calls={} jupiter_rate_limited={} rpc_calls={} seconds={:.1}",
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
            self.rpc_calls,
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

/// Pools that pay out SOL, USDC or USDT when the token is sold. Pools without pairing data are
/// kept, since nothing says they are not an exit.
pub fn exit_pools<'a>(mint: &str, pools: &'a [PoolResource]) -> Vec<&'a PoolResource> {
    pools.iter().filter(|pool| is_exit(mint, pool)).collect()
}

/// True when selling `mint` into the pool pays out SOL, USDC or USDT, or the pool has no
/// pairing data.
pub fn is_exit(mint: &str, pool: &PoolResource) -> bool {
    match (pool.base_mint(), pool.quote_mint()) {
        (Some(base), Some(quote)) => cashout_engine::pairs::is_exit_pool(mint, base, quote),
        _ => true,
    }
}

/// Engine pool snapshots from CoinGecko pools: reserve and 24 hour volume, with the engine's
/// current fixed 30 bps fee and a depth factor of one. Pools without a reserve are dropped.
pub fn engine_pools<'a>(
    pools: impl IntoIterator<Item = &'a PoolResource>,
) -> Vec<cashout_engine::PoolSnapshot> {
    pools
        .into_iter()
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
                exit_curve: None,
            })
        })
        .collect()
}

/// One calibration run over the tracked set. Stops early, keeping what it stored, if CoinGecko
/// rate limits persist. Logs the counters, including the calls spent.
pub async fn run_once<T: CgTransport, C: ResponseCache, A: AccountCache>(
    db: &sqlx::PgPool,
    cg: &BudgetedClient<T, C>,
    jupiter: &JupiterClient,
    onchain: Option<&RpcLoader<A>>,
    max_tokens: usize,
) -> Result<RunStats, sqlx::Error> {
    let started = Instant::now();
    let (cg_calls, cg_hits, cg_limited) = (cg.calls(), cg.cache_hits(), cg.rate_limited());
    let rpc_before = onchain.map_or(0, RpcLoader::calls);
    let (jup_calls, jup_limited) = (jupiter.calls(), jupiter.rate_limited());
    let tracked = crate::ingest::tracked_mints(db).await?;
    let order = sampling_order(&tracked, &last_sampled(db).await?, max_tokens);
    let mut stats = RunStats::default();
    for mint in order {
        stats.tokens_tried += 1;
        match sample_token(cg, jupiter, onchain, &mint).await {
            TokenOutcome::Sampled {
                samples,
                snapshot_at,
            } => {
                if !samples.is_empty() {
                    stats.tokens_sampled += 1;
                }
                for (sample, quote_at) in samples {
                    persist(db, &sample, snapshot_at, quote_at).await?;
                    if sample.rejection.is_none() {
                        stats.accepted += 1;
                    } else {
                        stats.rejected += 1;
                    }
                }
            }
            TokenOutcome::Skipped(reason) => {
                stats.skipped += 1;
                eprintln!("calibration: skip {mint}: {reason}");
            }
            TokenOutcome::RateLimited => {
                stats.skipped += 1;
                eprintln!(
                    "calibration: CoinGecko rate limit held after retries; stopping this run"
                );
                break;
            }
        }
    }
    stats.coingecko_calls = cg.calls() - cg_calls;
    stats.coingecko_cache_hits = cg.cache_hits() - cg_hits;
    stats.coingecko_rate_limited = cg.rate_limited() - cg_limited;
    stats.jupiter_calls = jupiter.calls() - jup_calls;
    stats.jupiter_rate_limited = jupiter.rate_limited() - jup_limited;
    stats.rpc_calls = onchain.map_or(0, RpcLoader::calls) - rpc_before;
    stats.seconds = started.elapsed().as_secs_f64();
    println!("{}", stats.log_line());
    Ok(stats)
}

/// The account reader for concentrated pools, from `SOLANA_RPC_URL` (mainnet, reads only), with
/// the Redis account cache when `REDIS_URL` connects. None, with a log line, when the URL is unset:
/// calibration then uses the constant product curve for every pool.
pub async fn onchain_loader_from_env()
-> Option<RpcLoader<crate::onchain::SharedCache<crate::ingest::AnyCache>>> {
    let Some(url) = std::env::var("SOLANA_RPC_URL")
        .ok()
        .filter(|value| !value.trim().is_empty())
    else {
        println!(
            "calibration: SOLANA_RPC_URL not set; concentrated pools use the constant product curve"
        );
        return None;
    };
    let cache = match std::env::var("REDIS_URL") {
        Ok(redis) if !redis.is_empty() => match crate::ingest::RedisCache::connect(&redis).await {
            Ok(cache) => crate::ingest::AnyCache::Redis(cache),
            Err(_) => crate::ingest::AnyCache::Memory(crate::ingest::MemoryCache::default()),
        },
        _ => crate::ingest::AnyCache::Memory(crate::ingest::MemoryCache::default()),
    };
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    Some(RpcLoader::new(
        http,
        url,
        crate::onchain::SharedCache(cache),
        crate::onchain::ACCOUNT_TTL_SECONDS,
    ))
}

/// Runs calibration every `CALIBRATION_INTERVAL_SECONDS` until the process exits. A failed run
/// is logged and the next one still starts on schedule. Never logs a key or URL.
pub async fn run_forever() -> Result<(), String> {
    let jupiter_key = std::env::var("JUPITER_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "JUPITER_API_KEY is not set".to_owned())?;
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set".to_owned())?;
    let db = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&database_url)
        .await
        .map_err(|_| "calibration could not connect to the database".to_owned())?;
    let cg = crate::ingest::client_from_env().await?;
    let jupiter = JupiterClient::new(jupiter_key);
    let onchain = onchain_loader_from_env().await;
    let interval = interval_seconds(
        std::env::var("CALIBRATION_INTERVAL_SECONDS")
            .ok()
            .as_deref(),
    );
    let tokens = max_tokens(std::env::var("CALIBRATION_MAX_TOKENS").ok().as_deref());
    println!("calibration: every {interval}s, up to {tokens} tokens per run");
    let mut ticker = tokio::time::interval(std::time::Duration::from_secs(interval));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        if let Err(error) = run_once(&db, &cg, &jupiter, onchain.as_ref(), tokens).await {
            eprintln!("calibration: run failed: {error}");
        }
    }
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
    use crate::cg::HttpReply;
    use crate::ingest::MemoryCache;
    use crate::test_support::{ok_json, scripted_server};
    use std::collections::HashMap;
    use std::time::Duration;

    /// CoinGecko fake: one fixed reply per path.
    struct FakeCg(HashMap<String, (u16, String)>);
    impl CgTransport for FakeCg {
        async fn get(&self, path: &str, _query: &[(&str, String)]) -> Result<HttpReply, String> {
            let (status, body) = self.0.get(path).cloned().unwrap_or((404, "{}".to_owned()));
            Ok(HttpReply {
                status,
                retry_after: None,
                body: body.into_bytes(),
            })
        }
    }

    fn quote_json(out_amount: u64) -> String {
        format!(
            r#"{{"inputMint":"M","inAmount":"1","outputMint":"{OUTPUT_STABLE_MINT}","outAmount":"{out_amount}","priceImpactPct":"0","routePlan":[{{"swapInfo":{{"label":"Raydium CLMM","ammKey":"pool"}}}}]}}"#
        )
    }

    #[tokio::test]
    async fn samples_every_size_against_a_fresh_snapshot() {
        let mint = "Mint111";
        let cg = FakeCg(HashMap::from([
            (format!("/onchain/networks/solana/tokens/{mint}"), (200, r#"{"data":{"attributes":{"decimals":6,"price_usd":"2.0"}}}"#.to_owned())),
            (format!("/onchain/networks/solana/tokens/{mint}/pools"), (200, r#"{"data":[{"attributes":{"address":"deep","reserve_in_usd":"50000000","volume_usd":{"h24":"1000000"}},"relationships":{"dex":{"data":{"id":"raydium-clmm"}}}}]}"#.to_owned())),
        ]));
        let cg = BudgetedClient::with_backoff(cg, MemoryCache::default(), Duration::from_millis(1));
        // Five quotes, one per size: 99.5 percent of each size in USDT units.
        let replies = SAMPLE_SIZES_USD
            .iter()
            .map(|size| ok_json(&quote_json((size * 0.995 * 1e6) as u64)))
            .collect();
        let jupiter = JupiterClient::with_base_url("test", scripted_server(replies).await);
        let TokenOutcome::Sampled { samples, .. } = sample_token(
            &cg,
            &jupiter,
            None::<&RpcLoader<cashout_clmm::rpc::NoCache>>,
            mint,
        )
        .await
        else {
            panic!("expected samples");
        };
        assert_eq!(samples.len(), 5);
        let first = &samples[0].0;
        assert_eq!(first.size_usd, 100.0);
        assert!((first.quoted_exit_usd - 99.5).abs() < 1e-6);
        assert_eq!(first.route_dex, "Raydium CLMM");
        assert_eq!(
            first.main_pool,
            Some(MainPool {
                address: "deep".to_owned(),
                dex: "raydium-clmm".to_owned()
            })
        );
        assert_eq!(first.rejection, None);
        assert_eq!(cg.calls(), 2);
        assert_eq!(jupiter.calls(), 5);
    }

    #[tokio::test]
    async fn pools_against_other_tokens_never_count_as_depth() {
        let mint = "Mint333";
        let sol = cashout_engine::pairs::EXIT_ASSETS[0];
        let pools = format!(
            r#"{{"data":[
            {{"attributes":{{"address":"main","reserve_in_usd":"40000"}},"relationships":{{"dex":{{"data":{{"id":"pumpswap"}}}},"base_token":{{"data":{{"id":"solana_{mint}"}}}},"quote_token":{{"data":{{"id":"solana_{sol}"}}}}}}}},
            {{"attributes":{{"address":"curve","reserve_in_usd":"80000"}},"relationships":{{"dex":{{"data":{{"id":"pump-fun"}}}},"base_token":{{"data":{{"id":"solana_APED"}}}},"quote_token":{{"data":{{"id":"solana_{mint}"}}}}}}}}
        ]}}"#
        );
        let cg = FakeCg(HashMap::from([
            (
                format!("/onchain/networks/solana/tokens/{mint}"),
                (
                    200,
                    r#"{"data":{"attributes":{"decimals":6,"price_usd":"1.0"}}}"#.to_owned(),
                ),
            ),
            (
                format!("/onchain/networks/solana/tokens/{mint}/pools"),
                (200, pools),
            ),
        ]));
        let cg = BudgetedClient::with_backoff(cg, MemoryCache::default(), Duration::from_millis(1));
        let replies = SAMPLE_SIZES_USD
            .iter()
            .map(|size| ok_json(&quote_json((size * 0.5 * 1e6) as u64)))
            .collect();
        let jupiter = JupiterClient::with_base_url("test", scripted_server(replies).await);
        let TokenOutcome::Sampled { samples, .. } = sample_token(
            &cg,
            &jupiter,
            None::<&RpcLoader<cashout_clmm::rpc::NoCache>>,
            mint,
        )
        .await
        else {
            panic!("expected samples");
        };
        let large = &samples.last().expect("a sample").0;
        assert_eq!(large.model_version, MODEL_VERSION);
        assert_eq!(
            large.main_pool.as_ref().map(|pool| pool.dex.as_str()),
            Some("pumpswap")
        );
        // Without an account reader both models count the same exit pools on the constant
        // product curve, so the estimate equals the baseline.
        let baseline = large.baseline_exit_usd.expect("baseline");
        assert!((large.predicted_exit_usd - baseline).abs() < 1e-9);
    }

    #[tokio::test]
    async fn a_token_without_price_is_skipped_before_any_quote() {
        let mint = "Mint222";
        let cg = FakeCg(HashMap::from([(
            format!("/onchain/networks/solana/tokens/{mint}"),
            (
                200,
                r#"{"data":{"attributes":{"decimals":6,"price_usd":null}}}"#.to_owned(),
            ),
        )]));
        let cg = BudgetedClient::with_backoff(cg, MemoryCache::default(), Duration::from_millis(1));
        let jupiter = JupiterClient::with_base_url("test", scripted_server(vec![]).await);
        assert!(matches!(
            sample_token(
                &cg,
                &jupiter,
                None::<&RpcLoader<cashout_clmm::rpc::NoCache>>,
                mint
            )
            .await,
            TokenOutcome::Skipped(_)
        ));
        assert_eq!(jupiter.calls(), 0);
    }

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
            rpc_calls: 9,
            seconds: 41.25,
        };
        assert_eq!(
            stats.log_line(),
            "calibration: tokens_tried=4 tokens_sampled=3 accepted=14 rejected=1 skipped=1 coingecko_calls=8 coingecko_cache_hits=0 coingecko_rate_limited=0 jupiter_calls=16 jupiter_rate_limited=1 rpc_calls=9 seconds=41.2"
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
    fn exit_pools_drop_pairs_against_other_tokens() {
        let sol = cashout_engine::pairs::EXIT_ASSETS[0];
        let body = format!(
            r#"{{"data":[
            {{"attributes":{{"address":"main","reserve_in_usd":"35769"}},"relationships":{{"base_token":{{"data":{{"id":"solana_JIMMY"}}}},"quote_token":{{"data":{{"id":"solana_{sol}"}}}}}}}},
            {{"attributes":{{"address":"curve","reserve_in_usd":"21427"}},"relationships":{{"base_token":{{"data":{{"id":"solana_APED"}}}},"quote_token":{{"data":{{"id":"solana_JIMMY"}}}}}}}},
            {{"attributes":{{"address":"unlabelled","reserve_in_usd":"100"}}}}
        ]}}"#
        );
        let pools: PoolEnvelope = serde_json::from_str(&body).expect("decode");
        let kept: Vec<_> = exit_pools("JIMMY", &pools.data)
            .iter()
            .map(|pool| pool.attributes.address.clone().unwrap_or_default())
            .collect();
        assert_eq!(kept, ["main", "unlabelled"]);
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
    fn baseline_is_scored_against_the_same_quote() {
        let sample = build_sample("m", 1_000.0, 990.0, 1_000.0, "Whirlpool", None, 3.0);
        assert_eq!(sample.model_version, "v1");
        assert_eq!(sample.baseline_exit_usd, None);
        let compared = sample.with_baseline(1_050.0);
        assert_eq!(compared.model_version, MODEL_VERSION);
        assert_eq!(compared.baseline_exit_usd, Some(1_050.0));
        assert!((compared.baseline_error_bps.expect("scored") - 500.0).abs() < 1e-9);
        assert!((compared.error_bps - 100.0).abs() < 1e-9);
        let stale = build_sample("m", 1_000.0, 990.0, 1_000.0, "Whirlpool", None, 30.0)
            .with_baseline(1_050.0);
        assert_eq!(stale.baseline_error_bps, None);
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
