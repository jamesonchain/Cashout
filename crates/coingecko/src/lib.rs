//! Typed CoinGecko Onchain client with Redis caching, request coalescing, and retries.

use redis::AsyncCommands;
use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, Notify};

pub const API_BASE: &str = "https://pro-api.coingecko.com/api/v3";
pub const TOKEN_TTL_SECONDS: u64 = 600;
pub const POOL_TTL_SECONDS: u64 = 20;
pub const TRADE_TTL_SECONDS: u64 = 30;
pub const LIQUIDITY_EVENT_TTL_SECONDS: u64 = 60;

#[derive(Debug, Deserialize)]
pub struct ApiResponse<T> {
    pub data: T,
}

#[derive(Debug, Deserialize)]
pub struct ApiListResponse<T> {
    pub data: Vec<T>,
}

#[derive(Debug, Deserialize)]
pub struct Resource<T> {
    pub id: String,
    #[serde(rename = "type")]
    pub resource_type: String,
    pub attributes: T,
}

#[derive(Debug, Deserialize)]
pub struct TokenAttributes {
    pub address: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    pub price_usd: Option<String>,
    pub total_reserve_in_usd: Option<String>,
    pub volume_usd: Option<VolumeUsd>,
    pub last_trade_timestamp: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TokenInfoAttributes {
    pub address: String,
    pub name: String,
    pub symbol: String,
    pub decimals: u8,
    pub gt_score: Option<f64>,
    pub holders: Option<Holders>,
    pub mint_authority: Option<String>,
    pub freeze_authority: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PoolAttributes {
    pub address: String,
    pub name: String,
    pub reserve_in_usd: Option<String>,
    pub token_price_usd: Option<String>,
    pub volume_usd: Option<VolumeUsd>,
    pub pool_created_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LiquidityEventAttributes {
    pub tx_hash: String,
    pub block_timestamp: String,
    pub kind: String,
    pub volume_in_usd: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Holders {
    pub count: Option<u64>,
    pub distribution_percentage: Option<HolderDistribution>,
}
#[derive(Debug, Deserialize)]
pub struct HolderDistribution {
    pub top_10: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct VolumeUsd {
    pub h24: Option<String>,
}

struct TokenBucket {
    tokens: f64,
    last: Instant,
}
impl TokenBucket {
    fn new() -> Self {
        Self {
            tokens: 400.0,
            last: Instant::now(),
        }
    }
    async fn take(&mut self) {
        loop {
            let elapsed = self.last.elapsed().as_secs_f64();
            self.tokens = (self.tokens + elapsed * (400.0 / 60.0)).min(400.0);
            self.last = Instant::now();
            if self.tokens >= 1.0 {
                self.tokens -= 1.0;
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    }
}

struct MemoryEntry {
    value: Vec<u8>,
    expires_at: Instant,
}
struct Flight {
    result: Mutex<Option<Result<Vec<u8>, String>>>,
    notify: Notify,
}

#[derive(Clone)]
pub struct CoinGeckoClient {
    client: Client,
    base_url: String,
    api_key: String,
    limiter: Arc<Mutex<TokenBucket>>,
    memory: Arc<Mutex<HashMap<String, MemoryEntry>>>,
    in_flight: Arc<Mutex<HashMap<String, Arc<Flight>>>>,
    redis: Option<Arc<Mutex<redis::aio::MultiplexedConnection>>>,
}

impl CoinGeckoClient {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            client: Client::new(),
            base_url: API_BASE.to_owned(),
            api_key: api_key.into(),
            limiter: Arc::new(Mutex::new(TokenBucket::new())),
            memory: Arc::new(Mutex::new(HashMap::new())),
            in_flight: Arc::new(Mutex::new(HashMap::new())),
            redis: None,
        }
    }
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }
    pub async fn with_redis(mut self, redis_url: &str) -> Result<Self, ClientError> {
        let client = redis::Client::open(redis_url)
            .map_err(|error| ClientError::message(error.to_string()))?;
        let connection = client
            .get_multiplexed_async_connection()
            .await
            .map_err(|error| ClientError::message(error.to_string()))?;
        self.redis = Some(Arc::new(Mutex::new(connection)));
        Ok(self)
    }

    async fn cache_get(&self, key: &str) -> Option<Vec<u8>> {
        if let Some(redis) = &self.redis
            && let Ok(value) = redis.lock().await.get::<_, Option<Vec<u8>>>(key).await
            && value.is_some()
        {
            return value;
        }
        let mut memory = self.memory.lock().await;
        if let Some(entry) = memory.get(key)
            && entry.expires_at > Instant::now()
        {
            return Some(entry.value.clone());
        }
        memory.remove(key);
        None
    }
    async fn cache_set(&self, key: &str, value: &[u8], ttl: u64) {
        if let Some(redis) = &self.redis {
            let _: Result<(), _> = redis.lock().await.set_ex(key, value, ttl).await;
        }
        let mut memory = self.memory.lock().await;
        memory.insert(
            key.to_owned(),
            MemoryEntry {
                value: value.to_vec(),
                expires_at: Instant::now() + Duration::from_secs(ttl),
            },
        );
    }

    async fn fetch_raw(&self, path: &str) -> Result<Vec<u8>, ClientError> {
        for attempt in 0..3_u64 {
            self.limiter.lock().await.take().await;
            let response = self
                .client
                .get(format!("{}{}", self.base_url, path))
                .header("x-cg-pro-api-key", &self.api_key)
                .send()
                .await
                .map_err(|error| ClientError::message(error.to_string()))?;
            let status = response.status();
            if status.is_success() {
                return response
                    .bytes()
                    .await
                    .map(|body| body.to_vec())
                    .map_err(|error| ClientError::message(error.to_string()));
            }
            if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
                tokio::time::sleep(Duration::from_millis(200 * (attempt + 1))).await;
                continue;
            }
            return Err(ClientError::Http(status.as_u16()));
        }
        Err(ClientError::RetriesExhausted)
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str, ttl: u64) -> Result<T, ClientError> {
        if let Some(bytes) = self.cache_get(path).await {
            return serde_json::from_slice(&bytes)
                .map_err(|error| ClientError::message(error.to_string()));
        }
        let flight = {
            let mut flights = self.in_flight.lock().await;
            if let Some(existing) = flights.get(path) {
                existing.clone()
            } else {
                let created = Arc::new(Flight {
                    result: Mutex::new(None),
                    notify: Notify::new(),
                });
                flights.insert(path.to_owned(), created.clone());
                drop(flights);
                let bytes = self
                    .fetch_raw(path)
                    .await
                    .map_err(|error| error.to_string());
                if let Ok(value) = &bytes {
                    self.cache_set(path, value, ttl).await;
                }
                *created.result.lock().await = Some(bytes);
                created.notify.notify_waiters();
                self.in_flight.lock().await.remove(path);
                created
            }
        };
        if flight.result.lock().await.is_none() {
            flight.notify.notified().await;
        }
        let result = flight
            .result
            .lock()
            .await
            .clone()
            .ok_or(ClientError::RetriesExhausted)?;
        let bytes = result.map_err(ClientError::message)?;
        serde_json::from_slice(&bytes).map_err(|error| ClientError::message(error.to_string()))
    }

    pub async fn token(
        &self,
        network: &str,
        address: &str,
    ) -> Result<ApiResponse<Resource<TokenAttributes>>, ClientError> {
        self.get_json(
            &format!("/onchain/networks/{network}/tokens/{address}"),
            TOKEN_TTL_SECONDS,
        )
        .await
    }
    /// Fetch token prices and market data in documented batches of at most 30 addresses.
    pub async fn tokens_multi(
        &self,
        network: &str,
        addresses: &[String],
    ) -> Result<Vec<Resource<TokenAttributes>>, ClientError> {
        let mut result = Vec::new();
        for batch in addresses.chunks(30) {
            if batch.is_empty() {
                continue;
            }
            let joined = batch.join(",");
            let response: ApiListResponse<Resource<TokenAttributes>> = self
                .get_json(
                    &format!("/onchain/networks/{network}/tokens/multi/{joined}"),
                    TOKEN_TTL_SECONDS,
                )
                .await?;
            result.extend(response.data);
        }
        Ok(result)
    }
    pub async fn token_info(
        &self,
        network: &str,
        address: &str,
    ) -> Result<ApiResponse<Resource<TokenInfoAttributes>>, ClientError> {
        self.get_json(
            &format!("/onchain/networks/{network}/tokens/{address}/info"),
            TOKEN_TTL_SECONDS,
        )
        .await
    }
    pub async fn top_pools(
        &self,
        network: &str,
        address: &str,
    ) -> Result<ApiListResponse<Resource<PoolAttributes>>, ClientError> {
        self.get_json(
            &format!("/onchain/networks/{network}/tokens/{address}/pools"),
            POOL_TTL_SECONDS,
        )
        .await
    }
    pub async fn liquidity_events(
        &self,
        network: &str,
        pool: &str,
    ) -> Result<ApiListResponse<Resource<LiquidityEventAttributes>>, ClientError> {
        self.get_json(
            &format!("/onchain/networks/{network}/pools/{pool}/liquidity_events"),
            LIQUIDITY_EVENT_TTL_SECONDS,
        )
        .await
    }
}

#[derive(Debug, Clone)]
pub enum ClientError {
    Http(u16),
    RetriesExhausted,
    Message(String),
}
impl ClientError {
    fn message(value: String) -> Self {
        Self::Message(value)
    }
}
impl std::fmt::Display for ClientError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{self:?}")
    }
}
impl std::error::Error for ClientError {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_decodes() {
        let fixture = include_str!("../../../fixtures/coingecko-solana-wsol-info.json");
        let parsed: ApiResponse<Resource<TokenInfoAttributes>> =
            serde_json::from_str(fixture).expect("fixture must decode");
        assert!(!parsed.data.attributes.address.is_empty());
    }
}
