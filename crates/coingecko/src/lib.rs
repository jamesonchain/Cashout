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
pub const POOL_TRADES_TTL_SECONDS: u64 = 10;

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
    #[serde(default)]
    pub relationships: Option<Relationships>,
}

/// JSON:API relationships. Pools carry `dex`, `base_token` and `quote_token`.
#[derive(Debug, Default, Deserialize)]
pub struct Relationships {
    pub dex: Option<RelationshipLink>,
    pub base_token: Option<RelationshipLink>,
    pub quote_token: Option<RelationshipLink>,
}
#[derive(Debug, Deserialize)]
pub struct RelationshipLink {
    pub data: Option<RelationshipId>,
}
#[derive(Debug, Deserialize)]
pub struct RelationshipId {
    pub id: String,
}
impl Relationships {
    pub fn dex_id(&self) -> Option<&str> {
        self.dex
            .as_ref()?
            .data
            .as_ref()
            .map(|data| data.id.as_str())
    }
    /// The base token's mint: the id with its `{network}_` prefix removed.
    pub fn base_mint(&self) -> Option<&str> {
        token_address(self.base_token.as_ref()?)
    }
    /// The quote token's mint: the id with its `{network}_` prefix removed.
    pub fn quote_mint(&self) -> Option<&str> {
        token_address(self.quote_token.as_ref()?)
    }
}

/// Token relationship ids read `{network}_{address}`, for example `solana_So111...`.
fn token_address(link: &RelationshipLink) -> Option<&str> {
    let id = link.data.as_ref()?.id.as_str();
    id.split_once('_').map(|(_, address)| address)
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
    #[serde(default)]
    pub categories: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub struct PoolAttributes {
    pub address: String,
    pub name: String,
    pub reserve_in_usd: Option<String>,
    pub token_price_usd: Option<String>,
    /// USD prices of the pool's base and quote tokens.
    #[serde(default)]
    pub base_token_price_usd: Option<String>,
    #[serde(default)]
    pub quote_token_price_usd: Option<String>,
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
    #[serde(rename = "11_20")]
    pub rank_11_20: Option<String>,
    #[serde(rename = "21_40")]
    pub rank_21_40: Option<String>,
    pub rest: Option<String>,
}

/// `/onchain/networks/{network}/pools/{pool}/trades`, fields read from a live response.
#[derive(Debug, Deserialize)]
pub struct TradeAttributes {
    pub tx_hash: String,
    pub kind: String,
    pub block_timestamp: String,
    pub volume_in_usd: Option<String>,
    pub from_token_address: Option<String>,
    pub to_token_address: Option<String>,
    pub price_from_in_usd: Option<String>,
    pub price_to_in_usd: Option<String>,
    #[serde(default)]
    pub is_anomalous: Option<bool>,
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
    result: Mutex<Option<Result<Vec<u8>, ClientError>>>,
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
                // Keep the typed error so callers can tell a 404 from an outage.
                let bytes = self.fetch_raw(path).await;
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
        let bytes = result?;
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
    pub async fn pool_trades(
        &self,
        network: &str,
        pool: &str,
    ) -> Result<ApiListResponse<Resource<TradeAttributes>>, ClientError> {
        self.get_json(
            &format!("/onchain/networks/{network}/pools/{pool}/trades"),
            POOL_TRADES_TTL_SECONDS,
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
        let distribution = parsed
            .data
            .attributes
            .holders
            .and_then(|holders| holders.distribution_percentage)
            .expect("fixture has a holder distribution");
        assert!(distribution.top_10.is_some());
        assert!(distribution.rank_11_20.is_some());
        assert!(distribution.rank_21_40.is_some());
        assert!(distribution.rest.is_some());
    }

    // Shapes copied from live responses on 2026-12-08.
    #[test]
    fn pool_relationships_and_trades_decode() {
        let pools = r#"{"data":[{"id":"solana_58fz","type":"pool","attributes":{"address":"58fz","name":"VINE / SOL","reserve_in_usd":"1156161.6","token_price_usd":"0.0067","volume_usd":{"h24":"189243.6"},"pool_created_at":"2025-01-23T00:00:00Z"},"relationships":{"base_token":{"data":{"id":"solana_6AJc","type":"token"}},"quote_token":{"data":{"id":"solana_So11","type":"token"}},"dex":{"data":{"id":"raydium","type":"dex"}}}}]}"#;
        let parsed: ApiListResponse<Resource<PoolAttributes>> =
            serde_json::from_str(pools).expect("pools decode");
        let relationships = parsed.data[0]
            .relationships
            .as_ref()
            .expect("relationships");
        assert_eq!(relationships.dex_id(), Some("raydium"));
        assert_eq!(relationships.base_mint(), Some("6AJc"));
        assert_eq!(relationships.quote_mint(), Some("So11"));
        assert_eq!(parsed.data[0].attributes.base_token_price_usd, None);
        let priced = r#"{"data":[{"id":"p","type":"pool","attributes":{"address":"Czfq","name":"SOL / USDC","reserve_in_usd":"13796013.9","base_token_price_usd":"55.3486","quote_token_price_usd":"0.99971"}}]}"#;
        let priced: ApiListResponse<Resource<PoolAttributes>> =
            serde_json::from_str(priced).expect("priced pool");
        assert_eq!(
            priced.data[0].attributes.base_token_price_usd.as_deref(),
            Some("55.3486")
        );
        assert_eq!(
            priced.data[0].attributes.quote_token_price_usd.as_deref(),
            Some("0.99971")
        );
        let trades = r#"{"data":[{"id":"t1","type":"trade","attributes":{"block_number":1,"block_timestamp":"2026-12-08T21:54:00Z","from_token_address":"6AJc","from_token_amount":"32.5","is_anomalous":false,"kind":"sell","price_from_in_currency_token":"0.0001","price_from_in_usd":"0.0066","price_to_in_currency_token":"1","price_to_in_usd":"59.98","to_token_address":"So11","to_token_amount":"0.0035","tx_from_address":"abc","tx_hash":"hash1","volume_in_usd":"0.21"}}],"meta":{}}"#;
        let parsed: ApiListResponse<Resource<TradeAttributes>> =
            serde_json::from_str(trades).expect("trades decode");
        assert_eq!(parsed.data[0].attributes.kind, "sell");
        assert_eq!(parsed.data[0].attributes.tx_hash, "hash1");
    }
}
