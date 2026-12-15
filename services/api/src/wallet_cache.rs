//! Caches finished wallet payslips for 60 seconds so repeat views are instant. Uses Redis when
//! available and falls back to memory. Every Redis call has a short timeout.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub const WALLET_TTL: Duration = Duration::from_secs(60);
const REDIS_TIMEOUT: Duration = Duration::from_millis(800);
const KEY_PREFIX: &str = "cashout:wallet:v1:";

pub struct WalletCache {
    redis: Option<Mutex<redis::aio::MultiplexedConnection>>,
    memory: Mutex<HashMap<String, (Instant, Vec<u8>)>>,
}

impl WalletCache {
    pub async fn connect(url: Option<&str>) -> Self {
        let redis = match url {
            Some(url) => match redis::Client::open(url) {
                Ok(client) => tokio::time::timeout(
                    Duration::from_secs(3),
                    client.get_multiplexed_async_connection(),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .map(Mutex::new),
                Err(_) => None,
            },
            None => None,
        };
        Self {
            redis,
            memory: Mutex::new(HashMap::new()),
        }
    }

    #[cfg(test)]
    pub fn memory_only() -> Self {
        Self {
            redis: None,
            memory: Mutex::new(HashMap::new()),
        }
    }

    pub async fn get(&self, address: &str) -> Option<Vec<u8>> {
        let key = format!("{KEY_PREFIX}{address}");
        if let Some(redis) = &self.redis {
            let mut connection = redis.lock().await;
            let found = tokio::time::timeout(
                REDIS_TIMEOUT,
                redis::cmd("GET")
                    .arg(&key)
                    .query_async::<Option<Vec<u8>>>(&mut *connection),
            )
            .await
            .ok()
            .and_then(Result::ok)
            .flatten();
            if found.is_some() {
                return found;
            }
        }
        let mut memory = self.memory.lock().await;
        match memory.get(&key) {
            Some((stored, value)) if stored.elapsed() < WALLET_TTL => Some(value.clone()),
            Some(_) => {
                memory.remove(&key);
                None
            }
            None => None,
        }
    }

    pub async fn set(&self, address: &str, value: &[u8]) {
        let key = format!("{KEY_PREFIX}{address}");
        if let Some(redis) = &self.redis {
            let mut connection = redis.lock().await;
            let _ = tokio::time::timeout(
                REDIS_TIMEOUT,
                redis::cmd("SET")
                    .arg(&key)
                    .arg(value)
                    .arg("EX")
                    .arg(WALLET_TTL.as_secs())
                    .query_async::<()>(&mut *connection),
            )
            .await;
        }
        let mut memory = self.memory.lock().await;
        if memory.len() > 500 {
            memory.retain(|_, (stored, _)| stored.elapsed() < WALLET_TTL);
        }
        memory.insert(key, (Instant::now(), value.to_vec()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn memory_cache_returns_what_was_stored() {
        let cache = WalletCache::memory_only();
        assert!(cache.get("wallet").await.is_none());
        cache.set("wallet", br#"{"paper_total_usd":1}"#).await;
        assert_eq!(
            cache.get("wallet").await.as_deref(),
            Some(&br#"{"paper_total_usd":1}"#[..])
        );
        assert!(cache.get("other").await.is_none());
    }
}
