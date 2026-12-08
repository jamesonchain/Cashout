use std::env;

mod keeper;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let app_name = env::var("APP_NAME").unwrap_or_else(|_| "Cashout".to_owned());
    let interval = env::var("CALIBRATION_INTERVAL_SECONDS").unwrap_or_else(|_| "86400".to_owned());
    println!("{app_name} calibration worker configured for {interval}s intervals");
    if env::var("KEEPER_ENABLED").as_deref() == Ok("true") {
        keeper::run().await?;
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
