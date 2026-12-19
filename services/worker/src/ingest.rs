//! Pool snapshot ingest: fetches real Solana pools from the CoinGecko onchain endpoints
//! for the tracked token set and writes `tokens` and `pool_snapshots`.
//!
//! Budget rules:
//! * only tracked mints (the `tokens` table plus mints with calibration samples), capped;
//! * a mint is refreshed at most once every `MIN_REFRESH_SECONDS`;
//! * responses are cached under keys that never contain the API key;
//! * HTTP 429 backs off (Retry-After or exponential) and a run stops once the limit holds;
//! * each run logs the CoinGecko calls it used.

use crate::cg::{
    CgTransport, NETWORK, PoolEnvelope, ReqwestTransport, TokenListEnvelope, parse_usd,
};
use serde::de::DeserializeOwned;
use sqlx::{PgPool, Row};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const MIN_REFRESH_SECONDS: u64 = 900;
pub const DEFAULT_MAX_TOKENS: usize = 100;
const MULTI_BATCH: usize = 30;
const MAX_RETRIES: u32 = 4;
const MAX_BACKOFF: Duration = Duration::from_secs(60);
const CACHE_PREFIX: &str = "cashout:cg:v1:";
/// A cache call that stalls is treated as a miss so a dead connection never blocks a run.
const CACHE_TIMEOUT: Duration = Duration::from_secs(3);

/// A response cache. Redis in production, memory in tests and as a fallback.
pub trait ResponseCache: Send + Sync {
    fn get(&self, key: &str) -> impl Future<Output = Option<Vec<u8>>> + Send;
    fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) -> impl Future<Output = ()> + Send;
}

#[derive(Default)]
pub struct MemoryCache {
    entries: Mutex<HashMap<String, (Vec<u8>, Instant)>>,
}

impl ResponseCache for MemoryCache {
    async fn get(&self, key: &str) -> Option<Vec<u8>> {
        let mut entries = self.entries.lock().ok()?;
        match entries.get(key) {
            Some((value, expires)) if *expires > Instant::now() => Some(value.clone()),
            Some(_) => {
                entries.remove(key);
                None
            }
            None => None,
        }
    }
    async fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.insert(
                key.to_owned(),
                (
                    value.to_vec(),
                    Instant::now() + Duration::from_secs(ttl_seconds),
                ),
            );
        }
    }
}

pub struct RedisCache {
    /// A multiplexed connection is cloned per command and pipelines them, so concurrent reads do
    /// not wait on each other.
    connection: redis::aio::MultiplexedConnection,
}

impl RedisCache {
    /// Connects to Redis. Errors never include the URL.
    pub async fn connect(url: &str) -> Result<Self, String> {
        let client = redis::Client::open(url).map_err(|_| "invalid REDIS_URL".to_owned())?;
        let connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| format!("redis connect failed: {}", error.kind_name()))?;
        Ok(Self { connection })
    }
}

trait RedisKind {
    fn kind_name(&self) -> &'static str;
}
impl RedisKind for redis::RedisError {
    fn kind_name(&self) -> &'static str {
        match self.kind() {
            redis::ErrorKind::AuthenticationFailed => "authentication failed",
            redis::ErrorKind::IoError => "io error",
            redis::ErrorKind::InvalidClientConfig => "invalid client config",
            _ => "other",
        }
    }
}

impl ResponseCache for RedisCache {
    async fn get(&self, key: &str) -> Option<Vec<u8>> {
        let mut connection = self.connection.clone();
        tokio::time::timeout(
            CACHE_TIMEOUT,
            redis::cmd("GET")
                .arg(key)
                .query_async::<Option<Vec<u8>>>(&mut connection),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
    }
    async fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) {
        let mut connection = self.connection.clone();
        let _ = tokio::time::timeout(
            CACHE_TIMEOUT,
            redis::cmd("SET")
                .arg(key)
                .arg(value)
                .arg("EX")
                .arg(ttl_seconds)
                .query_async::<()>(&mut connection),
        )
        .await;
    }
}

/// Either cache, chosen at startup.
pub enum AnyCache {
    Redis(RedisCache),
    Memory(MemoryCache),
}

impl ResponseCache for AnyCache {
    async fn get(&self, key: &str) -> Option<Vec<u8>> {
        match self {
            Self::Redis(cache) => cache.get(key).await,
            Self::Memory(cache) => cache.get(key).await,
        }
    }
    async fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) {
        match self {
            Self::Redis(cache) => cache.set(key, value, ttl_seconds).await,
            Self::Memory(cache) => cache.set(key, value, ttl_seconds).await,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum IngestError {
    /// 429 persisted through every retry. The run stops to protect the budget.
    RateLimited,
    Http(u16),
    Transport(String),
    Decode(String),
}

impl std::fmt::Display for IngestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RateLimited => write!(formatter, "CoinGecko rate limit held after retries"),
            Self::Http(status) => write!(formatter, "CoinGecko HTTP {status}"),
            Self::Transport(message) => write!(formatter, "CoinGecko transport: {message}"),
            Self::Decode(message) => write!(formatter, "CoinGecko decode: {message}"),
        }
    }
}
impl std::error::Error for IngestError {}

/// CoinGecko access with a cache, 429 backoff and call counting.
pub struct BudgetedClient<T, C> {
    transport: T,
    cache: C,
    base_backoff: Duration,
    calls: AtomicU32,
    cache_hits: AtomicU32,
    rate_limited: AtomicU32,
}

impl<T: CgTransport, C: ResponseCache> BudgetedClient<T, C> {
    pub fn new(transport: T, cache: C) -> Self {
        Self::with_backoff(transport, cache, Duration::from_secs(2))
    }
    pub fn with_backoff(transport: T, cache: C, base_backoff: Duration) -> Self {
        Self {
            transport,
            cache,
            base_backoff,
            calls: AtomicU32::new(0),
            cache_hits: AtomicU32::new(0),
            rate_limited: AtomicU32::new(0),
        }
    }
    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::Relaxed)
    }
    pub fn cache_hits(&self) -> u32 {
        self.cache_hits.load(Ordering::Relaxed)
    }
    pub fn rate_limited(&self) -> u32 {
        self.rate_limited.load(Ordering::Relaxed)
    }

    pub async fn get_json<V: DeserializeOwned>(
        &self,
        path: &str,
        ttl_seconds: u64,
    ) -> Result<V, IngestError> {
        let key = format!("{CACHE_PREFIX}{path}");
        if let Some(bytes) = self.cache.get(&key).await
            && let Ok(value) = serde_json::from_slice(&bytes)
        {
            self.cache_hits.fetch_add(1, Ordering::Relaxed);
            return Ok(value);
        }
        self.fetch(path, &key, ttl_seconds).await
    }

    /// Always calls CoinGecko, for reads that must be current, and refreshes the cache with the
    /// answer so later cached reads benefit.
    pub async fn get_json_fresh<V: DeserializeOwned>(
        &self,
        path: &str,
        ttl_seconds: u64,
    ) -> Result<V, IngestError> {
        self.fetch(path, &format!("{CACHE_PREFIX}{path}"), ttl_seconds)
            .await
    }

    async fn fetch<V: DeserializeOwned>(
        &self,
        path: &str,
        key: &str,
        ttl_seconds: u64,
    ) -> Result<V, IngestError> {
        for attempt in 0..=MAX_RETRIES {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let reply = self
                .transport
                .get(path, &[])
                .await
                .map_err(IngestError::Transport)?;
            match reply.status {
                200..=299 => {
                    let value = serde_json::from_slice(&reply.body)
                        .map_err(|error| IngestError::Decode(error.to_string()))?;
                    self.cache.set(key, &reply.body, ttl_seconds).await;
                    return Ok(value);
                }
                429 => {
                    self.rate_limited.fetch_add(1, Ordering::Relaxed);
                    if attempt == MAX_RETRIES {
                        return Err(IngestError::RateLimited);
                    }
                    tokio::time::sleep(self.backoff(attempt, reply.retry_after)).await;
                }
                500..=599 if attempt < MAX_RETRIES => {
                    tokio::time::sleep(self.backoff(attempt, None)).await;
                }
                status => return Err(IngestError::Http(status)),
            }
        }
        Err(IngestError::RateLimited)
    }

    fn backoff(&self, attempt: u32, retry_after: Option<u64>) -> Duration {
        retry_after
            .map(Duration::from_secs)
            .unwrap_or_else(|| self.base_backoff.saturating_mul(1 << attempt))
            .min(MAX_BACKOFF)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TokenMeta {
    pub mint: String,
    pub symbol: String,
    pub name: String,
    pub decimals: u8,
    pub price_usd: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PoolRow {
    pub pool_address: String,
    pub reserve_usd: f64,
    pub volume_24h_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TokenSnapshot {
    pub token: TokenMeta,
    pub pools: Vec<PoolRow>,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct IngestStats {
    pub tracked: usize,
    pub due: usize,
    pub skipped_fresh: usize,
    pub skipped_no_price: usize,
    pub skipped_no_pools: usize,
    pub failed: usize,
    pub snapshots: usize,
    pub pools_written: usize,
    pub coingecko_calls: u32,
    pub cache_hits: u32,
    pub rate_limited: u32,
    pub stopped_on_rate_limit: bool,
}

/// Mints that are tracked and not refreshed within the refresh window, capped at `max_tokens`.
pub fn due_mints(tracked: &[String], fresh: &HashSet<String>, max_tokens: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    tracked
        .iter()
        .filter(|mint| seen.insert(mint.as_str()) && !fresh.contains(mint.as_str()))
        .take(max_tokens)
        .cloned()
        .collect()
}

/// Fetches token metadata and pools for the due mints. No database access.
pub async fn fetch_snapshots<T: CgTransport, C: ResponseCache>(
    client: &BudgetedClient<T, C>,
    due: &[String],
    stats: &mut IngestStats,
) -> Vec<TokenSnapshot> {
    let mut metas = Vec::new();
    for batch in due.chunks(MULTI_BATCH) {
        let path = format!(
            "/onchain/networks/{NETWORK}/tokens/multi/{}",
            batch.join(",")
        );
        match client
            .get_json::<TokenListEnvelope>(&path, MIN_REFRESH_SECONDS)
            .await
        {
            Ok(envelope) => {
                for item in envelope.data {
                    let attributes = item.attributes;
                    match parse_usd(attributes.price_usd.as_deref()).filter(|price| *price > 0.0) {
                        Some(price_usd) => metas.push(TokenMeta {
                            mint: attributes.address,
                            symbol: attributes.symbol.unwrap_or_default(),
                            name: attributes.name.unwrap_or_default(),
                            decimals: attributes.decimals.unwrap_or(0),
                            price_usd,
                        }),
                        None => stats.skipped_no_price += 1,
                    }
                }
            }
            Err(IngestError::RateLimited) => {
                stats.stopped_on_rate_limit = true;
                return Vec::new();
            }
            Err(error) => {
                eprintln!("ingest: token batch failed: {error}");
                stats.failed += batch.len();
            }
        }
    }
    let mut snapshots = Vec::new();
    for token in metas {
        let path = format!("/onchain/networks/{NETWORK}/tokens/{}/pools", token.mint);
        match client
            .get_json::<PoolEnvelope>(&path, MIN_REFRESH_SECONDS)
            .await
        {
            Ok(envelope) => {
                // Only SOL and dollar pairs are exit depth; the keeper writes this to the registry.
                let pools: Vec<PoolRow> = envelope
                    .data
                    .into_iter()
                    .filter(|pool| crate::calibration::is_exit(&token.mint, pool))
                    .filter_map(|pool| {
                        let attributes = pool.attributes;
                        let reserve_usd = parse_usd(attributes.reserve_in_usd.as_deref())
                            .filter(|reserve| *reserve > 0.0)?;
                        Some(PoolRow {
                            pool_address: attributes.address?,
                            reserve_usd,
                            volume_24h_usd: parse_usd(
                                attributes
                                    .volume_usd
                                    .as_ref()
                                    .and_then(|volume| volume.h24.as_deref()),
                            ),
                        })
                    })
                    .collect();
                if pools.is_empty() {
                    stats.skipped_no_pools += 1;
                } else {
                    snapshots.push(TokenSnapshot { token, pools });
                }
            }
            Err(IngestError::RateLimited) => {
                stats.stopped_on_rate_limit = true;
                break;
            }
            Err(error) => {
                eprintln!("ingest: pools for {} failed: {error}", token.mint);
                stats.failed += 1;
            }
        }
    }
    snapshots
}

/// Tracked mints: the `tokens` table plus every mint with calibration samples.
pub async fn tracked_mints(db: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT mint FROM (SELECT mint, updated_at AS seen FROM tokens UNION ALL SELECT mint, max(quote_at) AS seen FROM accuracy_samples GROUP BY mint) t GROUP BY mint ORDER BY max(seen) DESC, mint",
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.try_get::<String, _>("mint").ok())
        .collect())
}

async fn fresh_mints(db: &PgPool) -> Result<HashSet<String>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT mint FROM pool_snapshots GROUP BY mint HAVING max(captured_at) > now() - make_interval(secs => $1)",
    )
    .bind(MIN_REFRESH_SECONDS as f64)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.try_get::<String, _>("mint").ok())
        .collect())
}

async fn write_snapshots(db: &PgPool, snapshots: &[TokenSnapshot]) -> Result<usize, sqlx::Error> {
    let mut written = 0;
    let mut transaction = db.begin().await?;
    for snapshot in snapshots {
        let token = &snapshot.token;
        sqlx::query("INSERT INTO tokens (mint, network, symbol, name, decimals, updated_at) VALUES ($1, $2, $3, $4, $5, now()) ON CONFLICT (mint) DO UPDATE SET symbol = EXCLUDED.symbol, name = EXCLUDED.name, decimals = EXCLUDED.decimals, updated_at = now()")
            .bind(&token.mint)
            .bind(NETWORK)
            .bind(&token.symbol)
            .bind(&token.name)
            .bind(i16::from(token.decimals))
            .execute(&mut *transaction)
            .await?;
        for pool in &snapshot.pools {
            sqlx::query("INSERT INTO pool_snapshots (mint, pool_address, reserve_usd, price_usd, volume_24h_usd, captured_at) VALUES ($1, $2, $3::numeric, $4::numeric, $5::numeric, now())")
                .bind(&token.mint)
                .bind(&pool.pool_address)
                .bind(pool.reserve_usd.to_string())
                .bind(token.price_usd.to_string())
                .bind(pool.volume_24h_usd.map(|volume| volume.to_string()))
                .execute(&mut *transaction)
                .await?;
            written += 1;
        }
    }
    transaction.commit().await?;
    Ok(written)
}

/// Builds the production client from `COINGECKO_API_KEY` and `REDIS_URL`.
/// Falls back to an in memory cache, with a warning that names no secret, if Redis fails.
pub async fn client_from_env() -> Result<BudgetedClient<ReqwestTransport, AnyCache>, String> {
    let api_key = std::env::var("COINGECKO_API_KEY")
        .ok()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "COINGECKO_API_KEY is not set".to_owned())?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| error.to_string())?;
    let cache = match std::env::var("REDIS_URL") {
        Ok(url) if !url.is_empty() => match RedisCache::connect(&url).await {
            Ok(cache) => {
                println!("ingest: response cache is redis");
                AnyCache::Redis(cache)
            }
            Err(error) => {
                eprintln!("ingest: {error}; using in memory response cache");
                AnyCache::Memory(MemoryCache::default())
            }
        },
        _ => {
            eprintln!("ingest: REDIS_URL not set; using in memory response cache");
            AnyCache::Memory(MemoryCache::default())
        }
    };
    Ok(BudgetedClient::new(
        ReqwestTransport::new(http, api_key),
        cache,
    ))
}

/// Reads `INGEST_MAX_TOKENS`, defaulting to `DEFAULT_MAX_TOKENS`.
pub fn max_tokens_from_env() -> usize {
    std::env::var("INGEST_MAX_TOKENS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_MAX_TOKENS)
}

/// One ingest pass. Safe to call every keeper cycle: fresh mints are skipped.
pub async fn run_once<T: CgTransport, C: ResponseCache>(
    db: &PgPool,
    client: &BudgetedClient<T, C>,
    max_tokens: usize,
) -> Result<IngestStats, Box<dyn std::error::Error>> {
    let calls_before = client.calls();
    let hits_before = client.cache_hits();
    let limited_before = client.rate_limited();
    let tracked = tracked_mints(db).await?;
    let fresh = fresh_mints(db).await?;
    let due = due_mints(&tracked, &fresh, max_tokens);
    let mut stats = IngestStats {
        tracked: tracked.len(),
        due: due.len(),
        skipped_fresh: tracked.iter().filter(|mint| fresh.contains(*mint)).count(),
        ..IngestStats::default()
    };
    let snapshots = fetch_snapshots(client, &due, &mut stats).await;
    stats.snapshots = snapshots.len();
    stats.pools_written = write_snapshots(db, &snapshots).await?;
    stats.coingecko_calls = client.calls() - calls_before;
    stats.cache_hits = client.cache_hits() - hits_before;
    stats.rate_limited = client.rate_limited() - limited_before;
    println!(
        "ingest: tracked={} due={} fresh_skipped={} snapshots={} pools_written={} no_price={} no_pools={} failed={} coingecko_calls={} cache_hits={} rate_limited={} stopped_on_rate_limit={}",
        stats.tracked,
        stats.due,
        stats.skipped_fresh,
        stats.snapshots,
        stats.pools_written,
        stats.skipped_no_price,
        stats.skipped_no_pools,
        stats.failed,
        stats.coingecko_calls,
        stats.cache_hits,
        stats.rate_limited,
        stats.stopped_on_rate_limit
    );
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cg::HttpReply;
    use std::collections::VecDeque;

    /// Fake CoinGecko: scripted replies per path, records every call.
    #[derive(Default)]
    struct FakeHttp {
        replies: Mutex<HashMap<String, VecDeque<HttpReply>>>,
        log: Mutex<Vec<String>>,
    }

    impl FakeHttp {
        fn reply(&self, path: &str, status: u16, body: &str) {
            self.replies
                .lock()
                .expect("lock")
                .entry(path.to_owned())
                .or_default()
                .push_back(HttpReply {
                    status,
                    retry_after: None,
                    body: body.as_bytes().to_vec(),
                });
        }
        fn calls_to(&self, path: &str) -> usize {
            self.log
                .lock()
                .expect("lock")
                .iter()
                .filter(|called| called.as_str() == path)
                .count()
        }
    }

    impl CgTransport for FakeHttp {
        async fn get(&self, path: &str, _query: &[(&str, String)]) -> Result<HttpReply, String> {
            self.log.lock().expect("lock").push(path.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .get_mut(path)
                .and_then(VecDeque::pop_front)
                .ok_or_else(|| format!("unexpected call {path}"))
        }
    }

    const MINT_A: &str = "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump";
    const MINT_B: &str = "2qEHjDLDLbuBgRYvsxhc5D6uDWAivNFZGan56P1tpump";

    fn multi_path(mints: &[&str]) -> String {
        format!("/onchain/networks/solana/tokens/multi/{}", mints.join(","))
    }
    fn pools_path(mint: &str) -> String {
        format!("/onchain/networks/solana/tokens/{mint}/pools")
    }
    fn token_json(mint: &str, price: Option<&str>) -> String {
        let price = price.map_or("null".to_owned(), |value| format!("\"{value}\""));
        format!(
            r#"{{"id":"solana_{mint}","type":"token","attributes":{{"address":"{mint}","name":"Name","symbol":"SYM","decimals":6,"price_usd":{price},"total_reserve_in_usd":"1"}},"relationships":{{}}}}"#
        )
    }
    // Shape copied from a live /tokens/{mint}/pools response on 2026-12-08.
    const POOLS: &str = r#"{"data":[
        {"id":"solana_58fz","type":"pool","attributes":{"address":"58fzJMbX","name":"A / SOL","reserve_in_usd":"1156161.6122","volume_usd":{"m5":"1","h24":"250000.5"},"base_token_price_usd":"0.0067"},"relationships":{}},
        {"id":"solana_73sW","type":"pool","attributes":{"address":"73sWxVfZ","name":"A / SOL","reserve_in_usd":"11005.7455","volume_usd":{"h24":null}},"relationships":{}},
        {"id":"solana_dead","type":"pool","attributes":{"address":"deadpool","name":"A / X","reserve_in_usd":"0","volume_usd":{"h24":"1"}},"relationships":{}},
        {"id":"solana_aped","type":"pool","attributes":{"address":"apedcurve","name":"APED / A","reserve_in_usd":"90000","volume_usd":{"h24":"5"}},"relationships":{"base_token":{"data":{"id":"solana_APED","type":"token"}},"quote_token":{"data":{"id":"solana_6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump","type":"token"}}}}
    ]}"#;

    fn client(http: FakeHttp) -> BudgetedClient<FakeHttp, MemoryCache> {
        BudgetedClient::with_backoff(http, MemoryCache::default(), Duration::from_millis(1))
    }

    #[test]
    fn due_mints_skips_fresh_duplicates_and_caps() {
        let tracked = vec![
            "a".to_owned(),
            "b".to_owned(),
            "a".to_owned(),
            "c".to_owned(),
            "d".to_owned(),
        ];
        let fresh = HashSet::from(["b".to_owned()]);
        assert_eq!(due_mints(&tracked, &fresh, 2), vec!["a", "c"]);
        assert_eq!(due_mints(&tracked, &fresh, 10), vec!["a", "c", "d"]);
    }

    #[tokio::test]
    async fn fetches_prices_and_pools_and_drops_empty_reserves() {
        let http = FakeHttp::default();
        let body = format!(
            r#"{{"data":[{},{}]}}"#,
            token_json(MINT_A, Some("0.0067")),
            token_json(MINT_B, None)
        );
        http.reply(&multi_path(&[MINT_A, MINT_B]), 200, &body);
        http.reply(&pools_path(MINT_A), 200, POOLS);
        let client = client(http);
        let mut stats = IngestStats::default();
        let due = vec![MINT_A.to_owned(), MINT_B.to_owned()];
        let snapshots = fetch_snapshots(&client, &due, &mut stats).await;
        assert_eq!(snapshots.len(), 1);
        let snapshot = &snapshots[0];
        assert_eq!(snapshot.token.mint, MINT_A);
        assert_eq!(snapshot.token.decimals, 6);
        assert!((snapshot.token.price_usd - 0.0067).abs() < 1e-12);
        assert_eq!(snapshot.pools.len(), 2);
        assert_eq!(snapshot.pools[0].volume_24h_usd, Some(250000.5));
        assert_eq!(snapshot.pools[1].volume_24h_usd, None);
        assert_eq!(stats.skipped_no_price, 1);
        assert_eq!(client.calls(), 2);
        assert_eq!(client.transport.calls_to(&pools_path(MINT_B)), 0);
    }

    #[tokio::test]
    async fn fresh_reads_skip_the_cache_but_refresh_it() {
        let http = FakeHttp::default();
        http.reply(&pools_path(MINT_A), 200, POOLS);
        http.reply(&pools_path(MINT_A), 200, POOLS);
        let client = client(http);
        let _: PoolEnvelope = client
            .get_json(&pools_path(MINT_A), 900)
            .await
            .expect("first");
        let _: PoolEnvelope = client
            .get_json_fresh(&pools_path(MINT_A), 900)
            .await
            .expect("fresh");
        assert_eq!(client.calls(), 2);
        assert_eq!(client.cache_hits(), 0);
        let _: PoolEnvelope = client
            .get_json(&pools_path(MINT_A), 900)
            .await
            .expect("cached");
        assert_eq!(client.cache_hits(), 1);
    }

    #[tokio::test]
    async fn cached_responses_do_not_spend_calls() {
        let http = FakeHttp::default();
        let body = format!(r#"{{"data":[{}]}}"#, token_json(MINT_A, Some("1")));
        http.reply(&multi_path(&[MINT_A]), 200, &body);
        http.reply(&pools_path(MINT_A), 200, POOLS);
        let client = client(http);
        let due = vec![MINT_A.to_owned()];
        let mut stats = IngestStats::default();
        fetch_snapshots(&client, &due, &mut stats).await;
        let again = fetch_snapshots(&client, &due, &mut stats).await;
        assert_eq!(again.len(), 1);
        assert_eq!(client.calls(), 2);
        assert_eq!(client.cache_hits(), 2);
    }

    #[tokio::test]
    async fn backs_off_on_429_then_succeeds() {
        let http = FakeHttp::default();
        let path = multi_path(&[MINT_A]);
        http.reply(&path, 429, "{}");
        http.reply(&path, 429, "{}");
        http.reply(
            &path,
            200,
            &format!(r#"{{"data":[{}]}}"#, token_json(MINT_A, Some("1"))),
        );
        let client = client(http);
        let started = Instant::now();
        let result = client.get_json::<TokenListEnvelope>(&path, 60).await;
        assert!(result.is_ok());
        assert_eq!(client.calls(), 3);
        assert_eq!(client.rate_limited(), 2);
        // 1 ms then 2 ms of backoff with the test base.
        assert!(started.elapsed() >= Duration::from_millis(3));
    }

    #[tokio::test]
    async fn persistent_429_stops_the_run_without_more_calls() {
        let http = FakeHttp::default();
        let path = multi_path(&[MINT_A]);
        for _ in 0..=MAX_RETRIES {
            http.reply(&path, 429, "{}");
        }
        let client = client(http);
        let mut stats = IngestStats::default();
        let snapshots = fetch_snapshots(&client, &[MINT_A.to_owned()], &mut stats).await;
        assert!(snapshots.is_empty());
        assert!(stats.stopped_on_rate_limit);
        assert_eq!(client.calls(), MAX_RETRIES + 1);
        assert_eq!(client.transport.calls_to(&pools_path(MINT_A)), 0);
    }

    #[tokio::test]
    async fn other_http_errors_fail_one_token_and_continue() {
        let http = FakeHttp::default();
        let body = format!(
            r#"{{"data":[{},{}]}}"#,
            token_json(MINT_A, Some("1")),
            token_json(MINT_B, Some("2"))
        );
        http.reply(&multi_path(&[MINT_A, MINT_B]), 200, &body);
        http.reply(&pools_path(MINT_A), 404, "{}");
        http.reply(&pools_path(MINT_B), 200, POOLS);
        let client = client(http);
        let mut stats = IngestStats::default();
        let due = vec![MINT_A.to_owned(), MINT_B.to_owned()];
        let snapshots = fetch_snapshots(&client, &due, &mut stats).await;
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].token.mint, MINT_B);
        assert_eq!(stats.failed, 1);
    }

    #[test]
    fn retry_after_header_wins_and_backoff_is_capped() {
        let client = client(FakeHttp::default());
        assert_eq!(client.backoff(0, Some(7)), Duration::from_secs(7));
        assert_eq!(client.backoff(2, None), Duration::from_millis(4));
        assert_eq!(client.backoff(0, Some(600)), MAX_BACKOFF);
    }
}
