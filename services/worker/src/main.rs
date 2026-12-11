use cashout_worker::health::{self, Heartbeat};
use std::{env, sync::Arc};

mod keeper;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let app_name = env::var("APP_NAME").unwrap_or_else(|_| "Cashout".to_owned());
    let interval = env::var("CALIBRATION_INTERVAL_SECONDS").unwrap_or_else(|_| "86400".to_owned());
    println!("{app_name} calibration worker configured for {interval}s intervals");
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
