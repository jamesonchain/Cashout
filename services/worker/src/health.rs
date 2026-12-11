//! A tiny HTTP health endpoint for platforms like Fly.io. No framework, no secrets in output.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Unix time of the last finished keeper cycle, or 0 before the first one.
#[derive(Default)]
pub struct Heartbeat(AtomicI64);

impl Heartbeat {
    pub fn beat(&self, unix: i64) {
        self.0.store(unix, Ordering::Relaxed);
    }
    pub fn last(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// 200 when the keeper is off, still in its first cycle within the grace period, or its last
/// cycle is recent. 503 when cycles have stopped finishing.
pub fn status(
    keeper_enabled: bool,
    started_unix: i64,
    last_cycle_unix: i64,
    now_unix: i64,
    max_age_secs: i64,
) -> (u16, String) {
    if !keeper_enabled {
        return (200, r#"{"status":"ok","keeper":"disabled"}"#.to_owned());
    }
    let reference = if last_cycle_unix > 0 {
        last_cycle_unix
    } else {
        started_unix
    };
    let age = now_unix.saturating_sub(reference);
    let healthy = age <= max_age_secs;
    let body = format!(
        r#"{{"status":"{}","keeper":"enabled","last_cycle_unix":{},"seconds_since":{}}}"#,
        if healthy { "ok" } else { "stalled" },
        last_cycle_unix,
        age
    );
    (if healthy { 200 } else { 503 }, body)
}

/// Serves `GET /healthz` on `port` until the process exits.
pub async fn serve(
    port: u16,
    keeper_enabled: bool,
    heartbeat: Arc<Heartbeat>,
    max_age_secs: i64,
) -> std::io::Result<()> {
    let started = chrono::Utc::now().timestamp();
    let listener = TcpListener::bind(("0.0.0.0", port)).await?;
    loop {
        let (mut stream, _) = listener.accept().await?;
        let heartbeat = heartbeat.clone();
        tokio::spawn(async move {
            let mut buffer = [0_u8; 1024];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            let (code, body) = if request.starts_with("GET /healthz") {
                status(
                    keeper_enabled,
                    started,
                    heartbeat.last(),
                    chrono::Utc::now().timestamp(),
                    max_age_secs,
                )
            } else {
                (404, r#"{"status":"not_found"}"#.to_owned())
            };
            let reason = match code {
                200 => "OK",
                404 => "Not Found",
                _ => "Service Unavailable",
            };
            let response = format!(
                "HTTP/1.1 {code} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_keeper_is_healthy() {
        assert_eq!(status(false, 0, 0, 10_000, 900).0, 200);
    }

    #[test]
    fn first_cycle_has_a_grace_period() {
        assert_eq!(status(true, 1_000, 0, 1_500, 900).0, 200);
        assert_eq!(status(true, 1_000, 0, 2_000, 900).0, 503);
    }

    #[test]
    fn stalled_cycles_report_unavailable() {
        let (code, body) = status(true, 0, 5_000, 5_600, 900);
        assert_eq!(code, 200);
        assert!(body.contains(r#""seconds_since":600"#));
        let (code, body) = status(true, 0, 5_000, 7_000, 900);
        assert_eq!(code, 503);
        assert!(body.contains("stalled"));
    }
}
