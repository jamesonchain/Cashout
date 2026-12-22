//! Concentrated pools read from their live accounts for the token exit estimate.

use cashout_clmm::curve::Leg;
use cashout_clmm::rpc::{AccountCache, CurveError, RpcLoader};
use solana_pubkey::Pubkey;
use std::str::FromStr;
use std::time::Duration;

/// Pool accounts move every block; the cache only spares repeat reads across requests.
pub const ACCOUNT_TTL_SECONDS: u64 = 10;
/// A slow cache counts as a miss, so it never holds up an estimate.
const CACHE_TIMEOUT: Duration = Duration::from_millis(300);

/// The account cache in Redis, shared by API instances. Without Redis it caches nothing.
pub struct RedisAccounts(pub Option<redis::aio::MultiplexedConnection>);

impl AccountCache for RedisAccounts {
    async fn get(&self, key: &str) -> Option<Vec<u8>> {
        let mut connection = self.0.clone()?;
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
        if let Some(mut connection) = self.0.clone() {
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
}

/// Connects the Redis account cache; failures leave it empty and never name the URL.
pub async fn redis_accounts(url: Option<&str>) -> RedisAccounts {
    let Some(url) = url.filter(|value| !value.is_empty()) else {
        return RedisAccounts(None);
    };
    let connection = match redis::Client::open(url) {
        Ok(client) => client.get_multiplexed_async_connection().await.ok(),
        Err(_) => None,
    };
    RedisAccounts(connection)
}

/// CoinGecko DEX ids whose pools are read and simulated: Whirlpool, Raydium CLMM, Meteora DLMM
/// and PumpSwap.
pub const ONCHAIN_DEX_IDS: [&str; 4] = ["orca", "raydium-clmm", "meteora", "pumpswap"];
/// Pools simulated per token, deepest first.
pub const ONCHAIN_POOLS_PER_TOKEN: usize = 3;
/// Longest wait for one pool's accounts.
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(3);

/// What a pool needs for a simulated exit: its address, the other token and that token's price.
pub struct PoolSide<'a> {
    pub address: &'a str,
    pub other_mint: &'a str,
    pub other_price_usd: f64,
}

/// The pool's dollar exit curve and fee in basis points, or why it could not be built.
pub async fn dollar_curve<C: AccountCache>(
    loader: &RpcLoader<C>,
    side: PoolSide<'_>,
    mint: &str,
    decimals: u8,
    price_usd: f64,
    now: i64,
) -> Result<(Vec<(f64, f64)>, f64), CurveError> {
    let other_decimals =
        cashout_engine::pairs::exit_asset_decimals(side.other_mint).ok_or_else(|| {
            CurveError::Failed("not paired with SOL or a dollar stablecoin".to_owned())
        })?;
    let pool = Pubkey::from_str(side.address)
        .map_err(|_| CurveError::Failed("pool address is not a public key".to_owned()))?;
    let sold = Pubkey::from_str(mint)
        .map_err(|_| CurveError::Failed("mint is not a public key".to_owned()))?
        .to_bytes();
    let received = Pubkey::from_str(side.other_mint)
        .map_err(|_| CurveError::Failed("pair mint is not a public key".to_owned()))?
        .to_bytes();
    let found = tokio::time::timeout(
        LOAD_TIMEOUT,
        loader.dollar_curve(
            &pool,
            Leg {
                mint: &sold,
                decimals,
                price_usd,
            },
            Leg {
                mint: &received,
                decimals: other_decimals,
                price_usd: side.other_price_usd,
            },
            now,
        ),
    )
    .await
    .map_err(|_| CurveError::Failed("timed out".to_owned()))??;
    Ok((found.curve, found.fee_bps))
}

/// One hop of a two hop exit: the pool and the token it pays out.
pub struct Hop<'a> {
    pub address: &'a str,
    pub receive_mint: &'a str,
}

/// A two hop exit curve in dollars and its combined fee in basis points. Raw amounts pass from
/// the first hop to the second, so only the exit asset needs a price.
#[allow(clippy::too_many_arguments)]
pub async fn two_hop_curve<C: AccountCache>(
    loader: &RpcLoader<C>,
    mint: &str,
    decimals: u8,
    price_usd: f64,
    first: Hop<'_>,
    second: Hop<'_>,
    exit_price_usd: f64,
    now: i64,
) -> Result<(Vec<(f64, f64)>, f64), CurveError> {
    let key = |text: &str, what: &str| {
        Pubkey::from_str(text)
            .map_err(|_| CurveError::Failed(format!("{what} is not a public key")))
    };
    let exit_decimals = cashout_engine::pairs::exit_asset_decimals(second.receive_mint)
        .ok_or_else(|| {
            CurveError::Failed("second hop does not pay out SOL or a dollar stablecoin".to_owned())
        })?;
    let (first_pool, second_pool) = (
        key(first.address, "first pool")?,
        key(second.address, "second pool")?,
    );
    let (sold, middle, received) = (
        key(mint, "mint")?.to_bytes(),
        key(first.receive_mint, "middle mint")?,
        key(second.receive_mint, "exit mint")?.to_bytes(),
    );
    let load = loader.two_hop_curve(
        &first_pool,
        &second_pool,
        Leg {
            mint: &sold,
            decimals,
            price_usd,
        },
        &middle,
        Leg {
            mint: &received,
            decimals: exit_decimals,
            price_usd: exit_price_usd,
        },
        now,
    );
    let found = tokio::time::timeout(LOAD_TIMEOUT, load)
        .await
        .map_err(|_| CurveError::Failed("timed out".to_owned()))??;
    Ok((found.curve, found.fee_bps))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_redis_the_cache_is_a_no_op() {
        let cache = redis_accounts(None).await;
        cache.set("key", b"value", 10).await;
        assert_eq!(cache.get("key").await, None);
    }

    #[tokio::test]
    async fn refuses_pools_without_a_cash_side() {
        let loader = RpcLoader::new(
            reqwest::Client::new(),
            "http://127.0.0.1:9",
            RedisAccounts(None),
            ACCOUNT_TTL_SECONDS,
        );
        let side = PoolSide {
            address: "Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE",
            other_mint: "APEDtokenMint11111111111111111111111111111",
            other_price_usd: 1.0,
        };
        let result = dollar_curve(
            &loader,
            side,
            "So11111111111111111111111111111111111111112",
            9,
            55.0,
            0,
        )
        .await;
        assert!(result.is_err());
    }
}
