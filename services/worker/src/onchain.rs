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

/// A two hop exit: sells `mint` into `first` for the token on its other side, then all of that
/// into `second`, which must pay out SOL, USDC or USDT. Raw amounts pass between the hops.
pub async fn two_hop_curve<C: AccountCache>(
    loader: &RpcLoader<C>,
    first: &PoolResource,
    second: &PoolResource,
    mint: &str,
    decimals: u8,
    price_usd: f64,
    now: i64,
) -> Result<OnchainCurve, CurveError> {
    let failed = |what: &str| CurveError::Failed(what.to_owned());
    let middle = match (first.base_mint(), first.quote_mint()) {
        (Some(base), Some(quote)) if base == mint => quote,
        (Some(base), Some(quote)) if quote == mint => base,
        _ => return Err(failed("first hop pairing is unknown")),
    };
    let (exit, exit_price) = match (second.base_mint(), second.quote_mint()) {
        (Some(base), Some(quote)) if base == middle => {
            (quote, second.attributes.quote_token_price_usd.as_deref())
        }
        (Some(base), Some(quote)) if quote == middle => {
            (base, second.attributes.base_token_price_usd.as_deref())
        }
        _ => return Err(failed("second hop does not trade the middle token")),
    };
    let exit_decimals = cashout_engine::pairs::exit_asset_decimals(exit)
        .ok_or_else(|| failed("second hop does not pay out SOL or a dollar stablecoin"))?;
    let exit_price = parse_usd(exit_price)
        .filter(|price| *price > 0.0)
        .ok_or_else(|| failed("second hop has no exit price"))?;
    let key = |text: Option<&str>, what: &str| {
        text.and_then(|value| Pubkey::from_str(value).ok())
            .ok_or_else(|| failed(what))
    };
    let first_pool = key(first.attributes.address.as_deref(), "first pool address")?;
    let second_pool = key(second.attributes.address.as_deref(), "second pool address")?;
    let sold = key(Some(mint), "mint")?.to_bytes();
    let middle_key = key(Some(middle), "middle mint")?;
    let received = key(Some(exit), "exit mint")?.to_bytes();
    let found = loader
        .two_hop_curve(
            &first_pool,
            &second_pool,
            Leg {
                mint: &sold,
                decimals,
                price_usd,
            },
            &middle_key,
            Leg {
                mint: &received,
                decimals: exit_decimals,
                price_usd: exit_price,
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

    fn clmm_fixture(name: &str) -> serde_json::Value {
        let path = format!(
            "{}/../../crates/clmm/fixtures/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json")
    }

    #[tokio::test]
    async fn chains_a_recorded_pumpswap_pool_into_a_recorded_whirlpool() {
        let pump = clmm_fixture("pumpswap-FnHWfV49ywCtGCDTyf34AVN8BiXxcgXUKqLctkrkP1gQ.json");
        let whirl = clmm_fixture("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let owned = |owner: &serde_json::Value, data: &serde_json::Value| {
            if data.is_null() {
                serde_json::Value::Null
            } else {
                serde_json::json!({"owner": owner, "data": [data, "base64"]})
            }
        };
        let token_program = serde_json::json!("TokenkegQfeZyiNwAJbNbGKPFXCWQBjX7oWSPZcExJX");
        let fee_program = serde_json::json!("pfeeUxB6jkeY1Hxd7CsFCAjcbHA9rWtchMGdZ6VojVZ");
        let replies = vec![
            rpc_reply(vec![owned(&pump["program"], &pump["pool_data"])]),
            rpc_reply(vec![
                owned(&token_program, &pump["base_vault_data"]),
                owned(&token_program, &pump["quote_vault_data"]),
                owned(&token_program, &pump["base_mint_data"]),
                owned(&fee_program, &pump["fee_config_data"]),
            ]),
            rpc_reply(vec![owned(&whirl["program"], &whirl["pool_data"])]),
            rpc_reply(
                whirl["tick_arrays"]
                    .as_array()
                    .expect("arrays")
                    .iter()
                    .map(|array| owned(&whirl["program"], &array["data"]))
                    .collect(),
            ),
        ];
        let url = scripted_server(replies).await;
        let loader = RpcLoader::new(
            reqwest::Client::new(),
            url.replace("/quote", ""),
            SharedCache(MemoryCache::default()),
            ACCOUNT_TTL_SECONDS,
        );
        let base = pump["base_mint"].as_str().expect("mint");
        let first = format!(
            r#"{{"data":[{{"attributes":{{"address":"{}","reserve_in_usd":"40000"}},"relationships":{{"base_token":{{"data":{{"id":"solana_{base}"}}}},"quote_token":{{"data":{{"id":"solana_{SOL}"}}}}}}}}]}}"#,
            pump["pool"].as_str().expect("pool")
        );
        let second = format!(
            r#"{{"data":[{{"attributes":{{"address":"{}","reserve_in_usd":"13000000","base_token_price_usd":"55.2","quote_token_price_usd":"0.9997"}},"relationships":{{"base_token":{{"data":{{"id":"solana_{SOL}"}}}},"quote_token":{{"data":{{"id":"solana_{USDC}"}}}}}}}}]}}"#,
            whirl["pool"].as_str().expect("pool")
        );
        let first: PoolResource = serde_json::from_str::<PoolEnvelope>(&first)
            .expect("first")
            .data
            .remove(0);
        let second: PoolResource = serde_json::from_str::<PoolEnvelope>(&second)
            .expect("second")
            .data
            .remove(0);
        // The token's price implied by the PumpSwap pool and the Whirlpool's SOL price.
        let result = two_hop_curve(&loader, &first, &second, base, 6, 2.155e-4, 0)
            .await
            .expect("two hop curve");
        let (size, received) = result.curve[0];
        // About 1.05 percent PumpSwap fee and the Whirlpool fee, with prices taken at different moments.
        assert!(
            received / size > 0.97 && received / size < 1.0,
            "{received} for {size}"
        );
        assert!(
            result.fee_bps > 105.0 && result.fee_bps < 115.0,
            "{}",
            result.fee_bps
        );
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
