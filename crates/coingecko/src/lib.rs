//! Typed CoinGecko Onchain client with a bounded request rate.

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const API_BASE: &str = "https://pro-api.coingecko.com/api/v3";

#[derive(Debug, Deserialize)]
pub struct ApiResponse<T> {
    pub data: T,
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

#[derive(Clone)]
pub struct CoinGeckoClient {
    client: Client,
    base_url: String,
    api_key: String,
    limiter: Arc<Mutex<TokenBucket>>,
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

impl CoinGeckoClient {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self {
            client: Client::new(),
            base_url: API_BASE.to_owned(),
            api_key: api_key.into(),
            limiter: Arc::new(Mutex::new(TokenBucket::new())),
        }
    }
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }
    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ClientError> {
        self.limiter.lock().await.take().await;
        let response = self
            .client
            .get(format!("{}{}", self.base_url, path))
            .header("x-cg-pro-api-key", &self.api_key)
            .send()
            .await
            .map_err(ClientError::Transport)?;
        let status = response.status();
        if status != StatusCode::OK {
            return Err(ClientError::Http(status.as_u16()));
        }
        response.json().await.map_err(ClientError::Decode)
    }
    pub async fn token(
        &self,
        network: &str,
        address: &str,
    ) -> Result<ApiResponse<Resource<TokenAttributes>>, ClientError> {
        self.get(&format!("/onchain/networks/{network}/tokens/{address}"))
            .await
    }
    pub async fn token_info(
        &self,
        network: &str,
        address: &str,
    ) -> Result<ApiResponse<Resource<TokenInfoAttributes>>, ClientError> {
        self.get(&format!(
            "/onchain/networks/{network}/tokens/{address}/info"
        ))
        .await
    }
}

#[derive(Debug)]
pub enum ClientError {
    Transport(reqwest::Error),
    Decode(reqwest::Error),
    Http(u16),
}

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
