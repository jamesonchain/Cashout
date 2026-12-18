use cashout_worker::health::{self, Heartbeat};
use std::{env, sync::Arc};

mod keeper;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let missing = missing_required(|name| env::var(name).ok());
    if !missing.is_empty() {
        eprintln!(
            "worker: refusing to start, missing required environment variables: {}. Set them in the service settings; values are never logged.",
            missing.join(", ")
        );
        std::process::exit(1);
    }
    let app_name = env::var("APP_NAME").unwrap_or_else(|_| "Cashout".to_owned());
    println!("{app_name} worker starting");
    if env::var("CALIBRATION_ENABLED").as_deref() == Ok("true") {
        tokio::spawn(async {
            if let Err(error) = cashout_worker::calibration::run_forever().await {
                eprintln!("calibration: not running: {error}");
            }
        });
    } else {
        println!(
            "calibration disabled; set CALIBRATION_ENABLED=true to sample Jupiter quotes on a schedule"
        );
    }
    let keeper_enabled = env::var("KEEPER_ENABLED").as_deref() == Ok("true");
    let heartbeat = Arc::new(Heartbeat::default());
    if let Some(port) = env::var("WORKER_HEALTH_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
    {
        let keeper_interval = env::var("KEEPER_INTERVAL_SECONDS")
            .ok()
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(300);
        // Unhealthy once three cycles in a row have not finished.
        let max_age = keeper_interval.saturating_mul(3).max(900);
        let beat = heartbeat.clone();
        tokio::spawn(async move {
            if let Err(error) = health::serve(port, keeper_enabled, beat, max_age).await {
                eprintln!("worker: health endpoint stopped: {error}");
            }
        });
    }
    if keeper_enabled {
        keeper::run(heartbeat).await?;
    } else {
        println!(
            "depth registry keeper disabled; set KEEPER_ENABLED=true to enable signed updates"
        );
        // Stay up as a service so Compose reports it running; exit cleanly on shutdown.
        wait_for_shutdown().await?;
    }
    Ok(())
}

async fn wait_for_shutdown() -> std::io::Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result?,
        _ = terminate.recv() => {}
    }
    println!("worker shutting down");
    Ok(())
}

/// Variables the worker cannot run without. Values are never read into logs.
const REQUIRED: [&str; 3] = ["REGISTRY_RPC_URL", "DATABASE_URL", "REDIS_URL"];

fn missing_required(get: impl Fn(&str) -> Option<String>) -> Vec<&'static str> {
    REQUIRED
        .into_iter()
        .filter(|name| get(name).is_none_or(|value| value.trim().is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_every_missing_or_empty_variable() {
        let all = |_: &str| Some("set".to_owned());
        assert!(missing_required(all).is_empty());
        let none = |_: &str| None;
        assert_eq!(
            missing_required(none),
            vec!["REGISTRY_RPC_URL", "DATABASE_URL", "REDIS_URL"]
        );
        let partial = |name: &str| {
            (name == "DATABASE_URL")
                .then(|| "set".to_owned())
                .or_else(|| (name == "REDIS_URL").then(|| " ".to_owned()))
        };
        assert_eq!(
            missing_required(partial),
            vec!["REGISTRY_RPC_URL", "REDIS_URL"]
        );
    }
}
