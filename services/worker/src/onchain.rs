//! Concentrated liquidity pools read from their accounts, for the calibration estimate.

use crate::cg::{PoolResource, parse_usd};
use crate::ingest::ResponseCache;
use cashout_clmm::curve::Leg;
use cashout_clmm::rpc::{AccountCache, CurveError, RpcLoader};
use solana_sdk::pubkey::Pubkey;
use std::str::FromStr;

/// Pool accounts move every block; a short cache only spares repeated reads within one token.
pub const ACCOUNT_TTL_SECONDS: u64 = 10;

/// Lets the shared response cache (Redis, or memory) hold account bytes.
pub struct SharedCache<C>(pub C);

impl<C: ResponseCache> AccountCache for SharedCache<C> {
    async fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.0.get(key).await
    }
    async fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) {
        self.0.set(key, value, ttl_seconds).await;
    }
}

/// A pool's simulated exit curve in dollars and its fee in basis points.
#[derive(Debug, Clone, PartialEq)]
pub struct OnchainCurve {
    pub curve: Vec<(f64, f64)>,
    pub fee_bps: f64,
}

/// Simulates selling `mint` into `pool` from its live accounts. The other side must be SOL, USDC
/// or USDT, priced by CoinGecko's pool data.
pub async fn exit_curve<C: AccountCache>(
    loader: &RpcLoader<C>,
    pool: &PoolResource,
    mint: &str,
    decimals: u8,
    price_usd: f64,
    now: i64,
) -> Result<OnchainCurve, CurveError> {
    let address = pool
        .attributes
        .address
        .as_deref()
        .ok_or_else(|| CurveError::Failed("pool has no address".to_owned()))?;
    let key = Pubkey::from_str(address)
        .map_err(|_| CurveError::Failed("pool address is not a public key".to_owned()))?;
    let (other, other_price) = match (pool.base_mint(), pool.quote_mint()) {
        (Some(base), Some(quote)) if base == mint => {
            (quote, pool.attributes.quote_token_price_usd.as_deref())
        }
        (Some(base), Some(quote)) if quote == mint => {
            (base, pool.attributes.base_token_price_usd.as_deref())
        }
        _ => return Err(CurveError::Failed("pool pairing is unknown".to_owned())),
    };
    let other_decimals = cashout_engine::pairs::exit_asset_decimals(other).ok_or_else(|| {
        CurveError::Failed("pool is not paired with SOL or a dollar stablecoin".to_owned())
    })?;
    let other_price = parse_usd(other_price)
        .filter(|price| *price > 0.0)
        .ok_or_else(|| CurveError::Failed("pool has no price for the other token".to_owned()))?;
    let sold = Pubkey::from_str(mint)
        .map_err(|_| CurveError::Failed("mint is not a public key".to_owned()))?
        .to_bytes();
    let received = Pubkey::from_str(other)
        .map_err(|_| CurveError::Failed("pair mint is not a public key".to_owned()))?
        .to_bytes();
    let found = loader
        .dollar_curve(
            &key,
            Leg {
                mint: &sold,
                decimals,
                price_usd,
            },
            Leg {
                mint: &received,
                decimals: other_decimals,
                price_usd: other_price,
            },
            now,
        )
        .await?;
    Ok(OnchainCurve {
        curve: found.curve,
        fee_bps: found.fee_bps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cg::PoolEnvelope;
    use crate::ingest::MemoryCache;
    use crate::test_support::{ok_json, scripted_server};

    const SOL: &str = "So11111111111111111111111111111111111111112";
    const USDC: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
    const PAIR: &str = "5rCf1DM8LjKTw4YqhnoLcngyZYeNnQqztScTogYHAS6";

    fn fixture() -> serde_json::Value {
        let path = format!(
            "{}/../../crates/clmm/fixtures/dlmm-{PAIR}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json")
    }

    fn rpc_reply(values: Vec<serde_json::Value>) -> &'static str {
        ok_json(&serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {"context": {"slot": 1}, "value": values}}).to_string())
    }

    fn pool(base: &str, quote: &str) -> PoolResource {
        let body = format!(
            r#"{{"data":[{{"attributes":{{"address":"{PAIR}","reserve_in_usd":"5000000","base_token_price_usd":"55.35","quote_token_price_usd":"0.9997"}},"relationships":{{"base_token":{{"data":{{"id":"solana_{base}"}}}},"quote_token":{{"data":{{"id":"solana_{quote}"}}}}}}}}]}}"#
        );
        serde_json::from_str::<PoolEnvelope>(&body)
            .expect("pool")
            .data
            .remove(0)
    }

    #[tokio::test]
    async fn builds_a_dollar_curve_from_a_recorded_dlmm_pair() {
        let json = fixture();
        let owner = json["program"].as_str().expect("program");
        let account = |data: &serde_json::Value| {
            if data.is_null() {
                serde_json::Value::Null
            } else {
                serde_json::json!({"owner": owner, "data": [data, "base64"]})
            }
        };
        let arrays = json["bin_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .map(|array| account(&array["data"]))
            .collect();
        let url = scripted_server(vec![
            rpc_reply(vec![account(&json["pair_data"])]),
            rpc_reply(arrays),
        ])
        .await;
        let loader = RpcLoader::new(
            reqwest::Client::new(),
            url.replace("/quote", ""),
            SharedCache(MemoryCache::default()),
            ACCOUNT_TTL_SECONDS,
        );
        let now = json["block_time"].as_i64().expect("time");
        let result = exit_curve(&loader, &pool(SOL, USDC), SOL, 9, 55.35, now)
            .await
            .expect("curve");
        // Selling 10 dollars of SOL returns just under 10 dollars, less the 0.04 percent base fee.
        let (size, received) = result.curve[0];
        assert_eq!(size, 10.0);
        assert!(received > 9.9 && received < 10.0, "{received}");
        assert!((result.fee_bps - 4.0).abs() < 1e-9);
        assert!(result.curve.windows(2).all(|pair| pair[1].1 >= pair[0].1));
    }

    #[tokio::test]
    async fn a_pair_with_no_bins_near_the_price_is_empty() {
        let json = fixture();
        let owner = json["program"].as_str().expect("program");
        let pair = serde_json::json!({"owner": owner, "data": [json["pair_data"], "base64"]});
        // The pair exists but none of its bin arrays do, so nothing can be sold into it.
        let arrays = json["bin_arrays"]
            .as_array()
            .expect("arrays")
            .iter()
            .map(|_| serde_json::Value::Null)
            .collect();
        let url = scripted_server(vec![rpc_reply(vec![pair]), rpc_reply(arrays)]).await;
        let loader = RpcLoader::new(
            reqwest::Client::new(),
            url.replace("/quote", ""),
            SharedCache(MemoryCache::default()),
            ACCOUNT_TTL_SECONDS,
        );
        let result = exit_curve(
            &loader,
            &pool(SOL, USDC),
            SOL,
            9,
            55.35,
            json["block_time"].as_i64().expect("time"),
        )
        .await;
        assert!(matches!(result, Err(CurveError::Empty(_))), "{result:?}");
    }

    #[tokio::test]
    async fn refuses_pools_it_cannot_price() {
        let loader = RpcLoader::new(
            reqwest::Client::new(),
            "http://127.0.0.1:9",
            SharedCache(MemoryCache::default()),
            ACCOUNT_TTL_SECONDS,
        );
        let other = "APEDtokenMint11111111111111111111111111111";
        assert!(
            exit_curve(&loader, &pool(other, SOL), SOL, 9, 55.0, 0)
                .await
                .is_err(),
            "pairing does not match the mint"
        );
        assert!(
            exit_curve(&loader, &pool(SOL, other), SOL, 9, 55.0, 0)
                .await
                .is_err(),
            "not paired with an exit asset"
        );
    }
}
