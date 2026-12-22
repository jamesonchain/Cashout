//! Reads pool accounts over Solana JSON-RPC, with a short cache, and builds the pool model.
//!
//! The RPC URL can hold an API key, so no error or log line includes it.

use crate::model::{PoolModel, Program, build, plan};
use base64::Engine;
use solana_pubkey::Pubkey;
use std::future::Future;

/// Accounts per getMultipleAccounts call; the RPC limit is 100.
const BATCH: usize = 100;

/// A byte cache, such as Redis, shared between requests.
pub trait AccountCache: Send + Sync {
    fn get(&self, key: &str) -> impl Future<Output = Option<Vec<u8>>> + Send;
    fn set(&self, key: &str, value: &[u8], ttl_seconds: u64) -> impl Future<Output = ()> + Send;
}

/// No caching.
pub struct NoCache;
impl AccountCache for NoCache {
    async fn get(&self, _key: &str) -> Option<Vec<u8>> {
        None
    }
    async fn set(&self, _key: &str, _value: &[u8], _ttl_seconds: u64) {}
}

/// An account's owner and data.
#[derive(Debug, Clone, PartialEq)]
pub struct Account {
    pub owner: Pubkey,
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub enum LoadError {
    Rpc(String),
    NotFound,
    /// The pool's owner program is not one this crate decodes.
    Unsupported(Pubkey),
    Decode(crate::bytes::DecodeError),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rpc(message) => write!(formatter, "rpc: {message}"),
            Self::NotFound => write!(formatter, "pool account not found"),
            Self::Unsupported(owner) => write!(formatter, "unsupported pool program {owner}"),
            Self::Decode(error) => write!(formatter, "decode: {error}"),
        }
    }
}
impl std::error::Error for LoadError {}

/// Cache value: one byte present flag, the 32 byte owner, then the data.
fn encode(account: &Option<Account>) -> Vec<u8> {
    match account {
        None => vec![0],
        Some(account) => {
            let mut bytes = Vec::with_capacity(33 + account.data.len());
            bytes.push(1);
            bytes.extend_from_slice(account.owner.as_ref());
            bytes.extend_from_slice(&account.data);
            bytes
        }
    }
}

fn decode(bytes: &[u8]) -> Option<Option<Account>> {
    match bytes.first()? {
        0 => Some(None),
        1 if bytes.len() >= 33 => {
            let owner = Pubkey::try_from(&bytes[1..33]).ok()?;
            Some(Some(Account {
                owner,
                data: bytes[33..].to_vec(),
            }))
        }
        _ => None,
    }
}

pub struct RpcLoader<C> {
    http: reqwest::Client,
    url: String,
    cache: C,
    ttl_seconds: u64,
    calls: std::sync::atomic::AtomicU32,
}

impl<C: AccountCache> RpcLoader<C> {
    pub fn new(http: reqwest::Client, url: impl Into<String>, cache: C, ttl_seconds: u64) -> Self {
        Self {
            http,
            url: url.into(),
            cache,
            ttl_seconds,
            calls: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// getMultipleAccounts requests sent so far, for the budget log.
    pub fn calls(&self) -> u32 {
        self.calls.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Accounts in the order asked, None where an account does not exist.
    pub async fn accounts(&self, keys: &[Pubkey]) -> Result<Vec<Option<Account>>, LoadError> {
        // One round trip per key, all at once: a remote cache must not add its latency per account.
        let mut found: Vec<Option<Option<Account>>> =
            futures_util::future::join_all(keys.iter().map(|key| async move {
                self.cache
                    .get(&cache_key(key))
                    .await
                    .and_then(|bytes| decode(&bytes))
            }))
            .await;
        let missing: Vec<usize> = found
            .iter()
            .enumerate()
            .filter(|(_, account)| account.is_none())
            .map(|(index, _)| index)
            .collect();
        for batch in missing.chunks(BATCH) {
            let wanted: Vec<String> = batch.iter().map(|index| keys[*index].to_string()).collect();
            let fetched = self.get_multiple(&wanted).await?;
            futures_util::future::join_all(batch.iter().zip(&fetched).map(
                |(index, account)| async move {
                    self.cache
                        .set(
                            &cache_key(&keys[*index]),
                            &encode(account),
                            self.ttl_seconds,
                        )
                        .await;
                },
            ))
            .await;
            for (index, account) in batch.iter().zip(fetched) {
                found[*index] = Some(account);
            }
        }
        Ok(found.into_iter().map(Option::flatten).collect())
    }

    async fn get_multiple(&self, keys: &[String]) -> Result<Vec<Option<Account>>, LoadError> {
        self.calls
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "getMultipleAccounts",
            "params": [keys, {"encoding": "base64", "commitment": "confirmed"}],
        });
        let response: serde_json::Value = self
            .http
            .post(&self.url)
            .json(&body)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| LoadError::Rpc(error.without_url().to_string()))?
            .json()
            .await
            .map_err(|error| LoadError::Rpc(error.without_url().to_string()))?;
        if let Some(error) = response.get("error") {
            return Err(LoadError::Rpc(
                error
                    .get("message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("error")
                    .to_owned(),
            ));
        }
        let values = response
            .pointer("/result/value")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| LoadError::Rpc("no result value".to_owned()))?;
        values.iter().map(parse_account).collect()
    }

    /// Loads a pool and the tick or bin arrays it needs, and builds its model.
    pub async fn pool_model(&self, pool: &Pubkey) -> Result<PoolModel, LoadError> {
        let account = self
            .accounts(&[*pool])
            .await?
            .pop()
            .flatten()
            .ok_or(LoadError::NotFound)?;
        let program =
            Program::from_owner(&account.owner).ok_or(LoadError::Unsupported(account.owner))?;
        let needed = plan(program, pool, &account.data).map_err(LoadError::Decode)?;
        let extras: Vec<Option<Vec<u8>>> = self
            .accounts(&needed)
            .await?
            .into_iter()
            .map(|found| found.map(|account| account.data))
            .collect();
        build(program, &account.data, &extras).map_err(LoadError::Decode)
    }
}

/// A pool's simulated exit curve in dollars and its fee in basis points.
#[derive(Debug, Clone, PartialEq)]
pub struct DollarCurve {
    pub curve: Vec<(f64, f64)>,
    pub fee_bps: f64,
}

/// Why a pool's dollar curve could not be used.
#[derive(Debug, Clone, PartialEq)]
pub enum CurveError {
    /// The pool was read and simulated, and holds no usable liquidity near the price.
    Empty(String),
    /// The pool could not be read or simulated.
    Failed(String),
}

impl std::fmt::Display for CurveError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty(reason) => write!(formatter, "empty pool: {reason}"),
            Self::Failed(reason) => write!(formatter, "{reason}"),
        }
    }
}

impl From<CurveError> for String {
    fn from(error: CurveError) -> Self {
        error.to_string()
    }
}

impl<C: AccountCache> RpcLoader<C> {
    /// Loads `pool` and simulates selling `sold` into it, priced in dollars with `received`.
    /// A pool that cannot pay back half of the smallest sample sale is reported as empty.
    pub async fn dollar_curve(
        &self,
        pool: &Pubkey,
        sold: crate::curve::Leg<'_>,
        received: crate::curve::Leg<'_>,
        now: i64,
    ) -> Result<DollarCurve, CurveError> {
        let model = self
            .pool_model(pool)
            .await
            .map_err(|error| CurveError::Failed(error.to_string()))?;
        let curve = crate::curve::usd_exit_curve(&model, sold, received, now).ok_or_else(|| {
            CurveError::Failed(
                "the pool does not trade this token, or a price is missing".to_owned(),
            )
        })?;
        if let Some(reason) = crate::curve::empty_reason(&curve) {
            return Err(CurveError::Empty(reason));
        }
        Ok(DollarCurve {
            curve,
            fee_bps: model.fee_rate() * 10_000.0,
        })
    }

    /// Two hop exit: sells `sold` into `first` for the token `middle`, then all of that into
    /// `second` for `received`.
    pub async fn two_hop_curve(
        &self,
        first: &Pubkey,
        second: &Pubkey,
        sold: crate::curve::Leg<'_>,
        middle: &Pubkey,
        received: crate::curve::Leg<'_>,
        now: i64,
    ) -> Result<DollarCurve, CurveError> {
        let failed = |error: LoadError| CurveError::Failed(error.to_string());
        let first_model = self.pool_model(first).await.map_err(failed)?;
        let second_model = self.pool_model(second).await.map_err(failed)?;
        let curve = crate::curve::two_hop_usd_curve(
            &first_model,
            &second_model,
            sold,
            &middle.to_bytes(),
            received,
            now,
        )
        .ok_or_else(|| {
            CurveError::Failed(
                "a hop does not trade the expected token, or a price is missing".to_owned(),
            )
        })?;
        if let Some(reason) = crate::curve::empty_reason(&curve) {
            return Err(CurveError::Empty(reason));
        }
        let kept = (1.0 - first_model.fee_rate()) * (1.0 - second_model.fee_rate());
        Ok(DollarCurve {
            curve,
            fee_bps: (1.0 - kept) * 10_000.0,
        })
    }

    /// A mint's decimals, read from its account.
    pub async fn mint_decimals(&self, mint: &Pubkey) -> Result<u8, CurveError> {
        let account = self
            .accounts(&[*mint])
            .await
            .map_err(|error| CurveError::Failed(error.to_string()))?
            .pop()
            .flatten();
        let account =
            account.ok_or_else(|| CurveError::Failed("mint account not found".to_owned()))?;
        crate::pumpswap::mint_decimals(&account.data)
            .map_err(|error| CurveError::Failed(error.to_string()))
    }
}

fn cache_key(key: &Pubkey) -> String {
    format!("cashout:account:{key}")
}

fn parse_account(value: &serde_json::Value) -> Result<Option<Account>, LoadError> {
    if value.is_null() {
        return Ok(None);
    }
    let owner = value
        .get("owner")
        .and_then(serde_json::Value::as_str)
        .and_then(|owner| owner.parse::<Pubkey>().ok())
        .ok_or_else(|| LoadError::Rpc("account without owner".to_owned()))?;
    let data = value
        .pointer("/data/0")
        .and_then(serde_json::Value::as_str)
        .and_then(|text| base64::engine::general_purpose::STANDARD.decode(text).ok())
        .ok_or_else(|| LoadError::Rpc("account without base64 data".to_owned()))?;
    Ok(Some(Account { owner, data }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use std::collections::HashMap;
    use std::str::FromStr;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct MemoryCache(Mutex<HashMap<String, Vec<u8>>>);
    impl AccountCache for MemoryCache {
        async fn get(&self, key: &str) -> Option<Vec<u8>> {
            self.0.lock().expect("lock").get(key).cloned()
        }
        async fn set(&self, key: &str, value: &[u8], _ttl_seconds: u64) {
            self.0
                .lock()
                .expect("lock")
                .insert(key.to_owned(), value.to_vec());
        }
    }

    /// A JSON-RPC server answering getMultipleAccounts from a map of address to account JSON.
    async fn rpc_server(
        accounts: HashMap<String, serde_json::Value>,
        calls: std::sync::Arc<AtomicUsize>,
    ) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut request = Vec::new();
                let mut buffer = [0_u8; 65_536];
                // Read headers and the JSON body.
                loop {
                    let read = socket.read(&mut buffer).await.unwrap_or(0);
                    if read == 0 {
                        break;
                    }
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request);
                    if let Some(split) = text.find("\r\n\r\n") {
                        let length = text
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length: ")
                                    .and_then(|value| value.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if request.len() >= split + 4 + length {
                            break;
                        }
                    }
                }
                calls.fetch_add(1, Ordering::SeqCst);
                let text = String::from_utf8_lossy(&request).to_string();
                let body: serde_json::Value =
                    serde_json::from_str(&text[text.find("\r\n\r\n").expect("split") + 4..])
                        .expect("json");
                let values: Vec<serde_json::Value> = body["params"][0]
                    .as_array()
                    .expect("keys")
                    .iter()
                    .map(|key| {
                        accounts
                            .get(key.as_str().expect("key"))
                            .cloned()
                            .unwrap_or(serde_json::Value::Null)
                    })
                    .collect();
                let reply = serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {"context": {"slot": 1}, "value": values}}).to_string();
                let _ = socket.write_all(format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).as_bytes()).await;
            }
        });
        format!("http://{address}")
    }

    #[test]
    fn cache_values_round_trip_and_remember_missing_accounts() {
        let account = Some(Account {
            owner: Pubkey::new_from_array([4; 32]),
            data: vec![1, 2, 3],
        });
        assert_eq!(decode(&encode(&account)), Some(account));
        assert_eq!(decode(&encode(&None)), Some(None));
        assert_eq!(decode(&[]), None);
    }

    #[tokio::test]
    async fn loads_a_recorded_whirlpool_and_serves_repeats_from_the_cache() {
        let json = fixture::load("whirlpool-Czfq3xZZDmsdGdUyrNLtRhGc47cXcZtLG4crryfu44zE.json");
        let owner = json["program"].as_str().expect("program");
        let mut accounts = HashMap::new();
        let account = |data: &str| serde_json::json!({"owner": owner, "data": [data, "base64"]});
        accounts.insert(
            json["pool"].as_str().expect("pool").to_owned(),
            account(json["pool_data"].as_str().expect("data")),
        );
        for array in json["tick_arrays"].as_array().expect("arrays") {
            if let Some(data) = array["data"].as_str() {
                accounts.insert(
                    array["address"].as_str().expect("address").to_owned(),
                    account(data),
                );
            }
        }
        let calls = std::sync::Arc::new(AtomicUsize::new(0));
        let url = rpc_server(accounts, calls.clone()).await;
        let loader = RpcLoader::new(reqwest::Client::new(), url, MemoryCache::default(), 10);
        let pool = Pubkey::from_str(json["pool"].as_str().expect("pool")).expect("key");
        let model = loader.pool_model(&pool).await.expect("model");
        let sol = Pubkey::from_str("So11111111111111111111111111111111111111112")
            .expect("sol")
            .to_bytes();
        let quote = &json["quotes"][1];
        let amount_in: f64 = quote["amount_in"]
            .as_str()
            .expect("in")
            .parse()
            .expect("number");
        let expected: f64 = quote["amount_out"]
            .as_str()
            .expect("out")
            .parse()
            .expect("number");
        let result = model.sell(&sol, amount_in, 0).expect("sells SOL");
        assert!((result.amount_out - expected).abs() / expected * 10_000.0 < 0.5);
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "the pool, then its tick arrays in one call"
        );
        loader.pool_model(&pool).await.expect("cached model");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "repeats come from the cache"
        );
        assert_eq!(loader.calls(), 2);
    }

    #[tokio::test]
    async fn unknown_programs_are_refused() {
        let pool = Pubkey::new_from_array([5; 32]);
        let accounts = HashMap::from([(
            pool.to_string(),
            serde_json::json!({"owner": Pubkey::new_from_array([6; 32]).to_string(), "data": ["AAAA", "base64"]}),
        )]);
        let url = rpc_server(accounts, std::sync::Arc::new(AtomicUsize::new(0))).await;
        let loader = RpcLoader::new(reqwest::Client::new(), url, NoCache, 10);
        assert!(matches!(
            loader.pool_model(&pool).await,
            Err(LoadError::Unsupported(_))
        ));
        assert!(matches!(
            loader.pool_model(&Pubkey::new_from_array([8; 32])).await,
            Err(LoadError::NotFound)
        ));
    }
}
