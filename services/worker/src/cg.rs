//! CoinGecko HTTP transport shared by the calibration job and the pool snapshot ingest.
//!
//! The API key is sent only as a request header. It is never part of a URL, a cache key,
//! an error message or a log line.

use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::future::Future;

pub const CG_BASE: &str = "https://pro-api.coingecko.com/api/v3";
pub const NETWORK: &str = "solana";

/// One HTTP reply, reduced to what the callers need.
#[derive(Debug, Clone)]
pub struct HttpReply {
    pub status: u16,
    /// Seconds from a `Retry-After` header, when the server sent one.
    pub retry_after: Option<u64>,
    pub body: Vec<u8>,
}

/// A GET against the CoinGecko API. Tests swap in a fake.
pub trait CgTransport: Send + Sync {
    fn get(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> impl Future<Output = Result<HttpReply, String>> + Send;
}

/// The real transport: reqwest with the pro API key header.
pub struct ReqwestTransport {
    client: Client,
    api_key: String,
    base_url: String,
}

impl ReqwestTransport {
    pub fn new(client: Client, api_key: impl Into<String>) -> Self {
        Self {
            client,
            api_key: api_key.into(),
            base_url: CG_BASE.to_owned(),
        }
    }
}

impl CgTransport for ReqwestTransport {
    async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<HttpReply, String> {
        let response = self
            .client
            .get(format!("{}{path}", self.base_url))
            .header("x-cg-pro-api-key", &self.api_key)
            .query(query)
            .send()
            .await
            .map_err(|error| error.without_url().to_string())?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse::<u64>().ok());
        let body = response
            .bytes()
            .await
            .map_err(|error| error.without_url().to_string())?
            .to_vec();
        Ok(HttpReply {
            status,
            retry_after,
            body,
        })
    }
}

/// Single attempt GET that decodes JSON. Used by the calibration job.
pub async fn cg_get<T: DeserializeOwned>(
    transport: &impl CgTransport,
    path: &str,
    query: &[(&str, String)],
) -> Result<T, String> {
    let reply = transport.get(path, query).await?;
    if !(200..300).contains(&reply.status) {
        return Err(format!("CoinGecko HTTP {} for {path}", reply.status));
    }
    serde_json::from_slice(&reply.body).map_err(|error| error.to_string())
}

/// `/onchain/networks/{network}/tokens/{mint}/pools`
#[derive(Debug, Deserialize)]
pub struct PoolEnvelope {
    pub data: Vec<PoolResource>,
}
#[derive(Debug, Deserialize)]
pub struct PoolResource {
    pub attributes: PoolAttrs,
    #[serde(default)]
    pub relationships: Option<PoolRelationships>,
}
/// JSON:API relationships on a pool: the DEX and the two tokens.
#[derive(Debug, Deserialize)]
pub struct PoolRelationships {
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
impl PoolResource {
    /// CoinGecko's DEX id for this pool, such as `raydium-clmm` or `orca`.
    pub fn dex_id(&self) -> Option<&str> {
        self.relationships
            .as_ref()?
            .dex
            .as_ref()?
            .data
            .as_ref()
            .map(|data| data.id.as_str())
    }
    /// The base token's mint, from an id that reads `{network}_{mint}`.
    pub fn base_mint(&self) -> Option<&str> {
        mint_of(self.relationships.as_ref()?.base_token.as_ref()?)
    }
    /// The quote token's mint, from an id that reads `{network}_{mint}`.
    pub fn quote_mint(&self) -> Option<&str> {
        mint_of(self.relationships.as_ref()?.quote_token.as_ref()?)
    }
}

fn mint_of(link: &RelationshipLink) -> Option<&str> {
    link.data.as_ref()?.id.split_once('_').map(|(_, mint)| mint)
}
#[derive(Debug, Deserialize)]
pub struct PoolAttrs {
    #[serde(default)]
    pub address: Option<String>,
    pub reserve_in_usd: Option<String>,
    pub volume_usd: Option<VolumeUsd>,
    /// USD prices of the pool's base and quote tokens.
    #[serde(default)]
    pub base_token_price_usd: Option<String>,
    #[serde(default)]
    pub quote_token_price_usd: Option<String>,
}
#[derive(Debug, Deserialize)]
pub struct VolumeUsd {
    pub h24: Option<String>,
}

/// `/onchain/networks/{network}/tokens/multi/{mints}`
#[derive(Debug, Deserialize)]
pub struct TokenListEnvelope {
    pub data: Vec<TokenListResource>,
}
#[derive(Debug, Deserialize)]
pub struct TokenListResource {
    pub attributes: TokenListAttrs,
}
#[derive(Debug, Deserialize)]
pub struct TokenListAttrs {
    pub address: String,
    pub name: Option<String>,
    pub symbol: Option<String>,
    pub decimals: Option<u8>,
    pub price_usd: Option<String>,
}

/// `/onchain/networks/{network}/tokens/{mint}`
#[derive(Debug, Deserialize)]
pub struct TokenEnvelope {
    pub data: TokenResource,
}
#[derive(Debug, Deserialize)]
pub struct TokenResource {
    pub attributes: TokenAttrs,
}
#[derive(Debug, Deserialize)]
pub struct TokenAttrs {
    pub decimals: u8,
    pub price_usd: Option<String>,
}

/// Parses a decimal string field, keeping only finite values.
pub fn parse_usd(value: Option<&str>) -> Option<f64> {
    value
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|number| number.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_reads_its_dex_id_and_tolerates_a_missing_one() {
        // Shape of a live /onchain/networks/solana/tokens/{mint}/pools item.
        let body = r#"{"data":[{"id":"solana_58fz","type":"pool","attributes":{"address":"58fz","reserve_in_usd":"1156161.6","volume_usd":{"h24":"189243.6"}},"relationships":{"base_token":{"data":{"id":"solana_6AJc","type":"token"}},"dex":{"data":{"id":"raydium-clmm","type":"dex"}}}},{"id":"solana_x","type":"pool","attributes":{"address":"x","reserve_in_usd":"10"}}]}"#;
        let pools: PoolEnvelope = serde_json::from_str(body).expect("pools decode");
        assert_eq!(pools.data[0].dex_id(), Some("raydium-clmm"));
        assert_eq!(pools.data[0].base_mint(), Some("6AJc"));
        assert_eq!(pools.data[0].quote_mint(), None);
        assert_eq!(pools.data[1].dex_id(), None);
    }

    #[test]
    fn pool_reads_both_token_prices() {
        // Shape of a live SOL / USDC pool.
        let body = r#"{"data":[{"attributes":{"address":"Czfq","reserve_in_usd":"13796013.9","base_token_price_usd":"55.3486","quote_token_price_usd":"0.99971"},"relationships":{"base_token":{"data":{"id":"solana_So11111111111111111111111111111111111111112"}},"quote_token":{"data":{"id":"solana_EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"}}}}]}"#;
        let pools: PoolEnvelope = serde_json::from_str(body).expect("pools decode");
        let attributes = &pools.data[0].attributes;
        assert_eq!(
            parse_usd(attributes.base_token_price_usd.as_deref()),
            Some(55.3486)
        );
        assert_eq!(
            parse_usd(attributes.quote_token_price_usd.as_deref()),
            Some(0.99971)
        );
    }

    #[test]
    fn single_token_reads_decimals_and_price() {
        let body = r#"{"data":{"id":"solana_m","type":"token","attributes":{"address":"m","name":"Bonk","symbol":"Bonk","decimals":5,"price_usd":"0.0000196"}}}"#;
        let token: TokenEnvelope = serde_json::from_str(body).expect("token decode");
        assert_eq!(token.data.attributes.decimals, 5);
        assert_eq!(
            parse_usd(token.data.attributes.price_usd.as_deref()),
            Some(0.0000196)
        );
    }
}
