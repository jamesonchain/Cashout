//! Jupiter quote and accuracy primitives used by the calibration worker.

pub mod calibration;
pub mod cg;
pub mod health;
pub mod ingest;
pub mod onchain;
pub mod registry;

#[cfg(test)]
pub(crate) mod test_support {
    /// Serves the scripted HTTP replies in order on a local port, one per connection, and
    /// returns the base URL.
    pub async fn scripted_server(replies: Vec<&'static str>) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            for reply in replies {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let mut buffer = [0_u8; 4096];
                let _ = socket.read(&mut buffer).await;
                let _ = socket.write_all(reply.as_bytes()).await;
            }
        });
        format!("http://{address}/quote")
    }

    /// A 200 JSON reply that closes the connection.
    pub fn ok_json(body: &str) -> &'static str {
        Box::leak(
            format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
                .into_boxed_str(),
        )
    }
}

use reqwest::{Client, StatusCode};
use serde::Deserialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

pub const JUPITER_QUOTE_URL: &str = "https://api.jup.ag/swap/v1/quote";

#[derive(Debug, Deserialize)]
pub struct QuoteResponse {
    #[serde(rename = "inputMint")]
    pub input_mint: String,
    #[serde(rename = "inAmount")]
    pub in_amount: String,
    #[serde(rename = "outputMint")]
    pub output_mint: String,
    #[serde(rename = "outAmount")]
    pub out_amount: String,
    #[serde(rename = "priceImpactPct")]
    pub price_impact_pct: String,
    #[serde(rename = "routePlan", default)]
    pub route_plan: Vec<RoutePlanEntry>,
}

#[derive(Debug, Deserialize)]
pub struct RoutePlanEntry {
    #[serde(rename = "swapInfo")]
    pub swap_info: SwapInfo,
}

#[derive(Debug, Deserialize)]
pub struct SwapInfo {
    pub label: Option<String>,
    #[serde(rename = "ammKey")]
    pub amm_key: String,
}

/// Retries for one Jupiter quote after a 429 or a 5xx.
pub const JUPITER_MAX_RETRIES: u64 = 4;
const JUPITER_MAX_BACKOFF: Duration = Duration::from_secs(30);

/// Wait before retry `attempt` (from zero): Retry-After when Jupiter sends it, otherwise one
/// second doubled each time, never above 30 seconds.
pub fn jupiter_backoff(attempt: u64, retry_after_seconds: Option<u64>) -> Duration {
    retry_after_seconds
        .map(Duration::from_secs)
        .unwrap_or_else(|| Duration::from_secs(1u64 << attempt.min(5)))
        .min(JUPITER_MAX_BACKOFF)
}

#[derive(Clone)]
pub struct JupiterClient {
    client: Client,
    api_key: String,
    base_url: String,
    calls: Arc<AtomicU32>,
    rate_limited: Arc<AtomicU32>,
}

impl JupiterClient {
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_base_url(api_key, JUPITER_QUOTE_URL)
    }
    pub fn with_base_url(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            // A quote that hangs must not stall a whole calibration run.
            client: Client::builder()
                .timeout(Duration::from_secs(12))
                .build()
                .unwrap_or_default(),
            api_key: api_key.into(),
            base_url: base_url.into(),
            calls: Arc::default(),
            rate_limited: Arc::default(),
        }
    }
    /// HTTP requests sent, retries included.
    pub fn calls(&self) -> u32 {
        self.calls.load(Ordering::Relaxed)
    }
    /// 429 replies received.
    pub fn rate_limited(&self) -> u32 {
        self.rate_limited.load(Ordering::Relaxed)
    }
    pub async fn quote(
        &self,
        input_mint: &str,
        output_mint: &str,
        raw_amount: u64,
    ) -> Result<QuoteResponse, QuoteError> {
        if input_mint.is_empty() || output_mint.is_empty() || raw_amount == 0 {
            return Err(QuoteError::InvalidInput);
        }
        for attempt in 0..=JUPITER_MAX_RETRIES {
            tokio::time::sleep(Duration::from_millis(400)).await;
            self.calls.fetch_add(1, Ordering::Relaxed);
            let response = self
                .client
                .get(&self.base_url)
                .header("x-api-key", &self.api_key)
                .query(&[
                    ("inputMint", input_mint),
                    ("outputMint", output_mint),
                    ("amount", &raw_amount.to_string()),
                    ("slippageBps", "50"),
                    ("restrictIntermediateTokens", "true"),
                    ("instructionVersion", "V2"),
                ])
                .send()
                .await
                .map_err(|error| QuoteError::Transport(error.to_string()))?;
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                self.rate_limited.fetch_add(1, Ordering::Relaxed);
            }
            if (status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error())
                && attempt < JUPITER_MAX_RETRIES
            {
                let retry_after = response
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.trim().parse::<u64>().ok());
                tokio::time::sleep(jupiter_backoff(attempt, retry_after)).await;
                continue;
            }
            if status == StatusCode::TOO_MANY_REQUESTS {
                return Err(QuoteError::RateLimited);
            }
            return response
                .error_for_status()
                .map_err(|error| QuoteError::Transport(error.to_string()))?
                .json()
                .await
                .map_err(|error| QuoteError::Decode(error.to_string()));
        }
        Err(QuoteError::RateLimited)
    }
}

#[derive(Debug, PartialEq)]
pub enum QuoteError {
    InvalidInput,
    Transport(String),
    Decode(String),
    RateLimited,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccuracySample {
    pub size_usd: f64,
    pub predicted_exit_usd: f64,
    pub quoted_exit_usd: f64,
    pub snapshot_age_seconds: f64,
    pub dex: String,
}

impl AccuracySample {
    pub fn error_bps(&self) -> f64 {
        if self.quoted_exit_usd <= 0.0 {
            return 0.0;
        }
        ((self.predicted_exit_usd - self.quoted_exit_usd).abs() / self.quoted_exit_usd * 10_000.0)
            .max(0.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AccuracySummary {
    pub count: usize,
    pub median_abs_error_bps: f64,
    pub p90_abs_error_bps: f64,
}

/// Nearest rank percentile on sorted values, matching the API scoreboard.
fn nearest_rank(sorted: &[f64], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted[rank.min(sorted.len()) - 1]
}

pub fn summarize(samples: &[AccuracySample]) -> AccuracySummary {
    let mut errors: Vec<f64> = samples.iter().map(AccuracySample::error_bps).collect();
    errors.sort_by(f64::total_cmp);
    if errors.is_empty() {
        return AccuracySummary {
            count: 0,
            median_abs_error_bps: 0.0,
            p90_abs_error_bps: 0.0,
        };
    }
    AccuracySummary {
        count: errors.len(),
        median_abs_error_bps: nearest_rank(&errors, 50),
        p90_abs_error_bps: nearest_rank(&errors, 90),
    }
}

pub fn update_depth_multiplier(previous: f64, observed_ratio: f64) -> f64 {
    let target = observed_ratio.clamp(0.5, 6.0);
    (previous * 0.8 + target * 0.2).clamp(0.5, 6.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn computes_error_in_basis_points() {
        let sample = AccuracySample {
            size_usd: 100.0,
            predicted_exit_usd: 99.0,
            quoted_exit_usd: 100.0,
            snapshot_age_seconds: 2.0,
            dex: "Meteora DLMM".to_owned(),
        };
        assert_eq!(sample.error_bps(), 100.0);
    }
    #[test]
    fn summarizes_median_and_p90() {
        let samples = (1..=10)
            .map(|value| AccuracySample {
                size_usd: 100.0,
                predicted_exit_usd: 100.0 + value as f64,
                quoted_exit_usd: 100.0,
                snapshot_age_seconds: 1.0,
                dex: "Raydium".to_owned(),
            })
            .collect::<Vec<_>>();
        let summary = summarize(&samples);
        assert_eq!(summary.count, 10);
        assert!(summary.p90_abs_error_bps >= summary.median_abs_error_bps);
        assert!((summary.median_abs_error_bps - 500.0).abs() < 1e-6);
        assert!((summary.p90_abs_error_bps - 900.0).abs() < 1e-6);
    }
    #[test]
    fn jupiter_backoff_doubles_honours_retry_after_and_caps() {
        assert_eq!(jupiter_backoff(0, None), Duration::from_secs(1));
        assert_eq!(jupiter_backoff(2, None), Duration::from_secs(4));
        assert_eq!(jupiter_backoff(9, None), Duration::from_secs(30));
        assert_eq!(jupiter_backoff(0, Some(7)), Duration::from_secs(7));
        assert_eq!(jupiter_backoff(0, Some(600)), Duration::from_secs(30));
    }
    #[tokio::test]
    async fn quote_retries_a_429_and_counts_every_call() {
        let body = r#"{"inputMint":"A","inAmount":"10","outputMint":"B","outAmount":"990000","priceImpactPct":"0.01","routePlan":[{"swapInfo":{"label":"Whirlpool","ammKey":"pool"}}]}"#;
        let ok = test_support::ok_json(body);
        let limited = "HTTP/1.1 429 Too Many Requests\r\nretry-after: 0\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        let url = test_support::scripted_server(vec![limited, ok]).await;
        let client = JupiterClient::with_base_url("test", url);
        let quote = client.quote("A", "B", 10).await.expect("quote after retry");
        assert_eq!(quote.out_amount, "990000");
        assert_eq!(client.calls(), 2);
        assert_eq!(client.rate_limited(), 1);
    }

    #[test]
    fn multiplier_is_guarded() {
        assert_eq!(update_depth_multiplier(1.0, 100.0), 2.0);
        assert_eq!(update_depth_multiplier(1.0, 0.0), 0.9);
    }
}
