//! One calibration run over the tracked set, by hand. Runs migrations first.
//!
//! Usage: `cargo run -p cashout-worker --bin calibrate [max_tokens]`. The scheduled worker runs the
//! same code every `CALIBRATION_INTERVAL_SECONDS` when `CALIBRATION_ENABLED=true`.

use cashout_worker::{JupiterClient, calibration};
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<(), String> {
    dotenvy::dotenv().ok();
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set".to_owned())?;
    let jupiter_key = std::env::var("JUPITER_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "JUPITER_API_KEY is not set".to_owned())?;
    let db = PgPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .map_err(|_| "database connection failed".to_owned())?;
    sqlx::migrate!("../../migrations")
        .run(&db)
        .await
        .map_err(|error| format!("migration: {error}"))?;
    let cg = cashout_worker::ingest::client_from_env().await?;
    let jupiter = JupiterClient::new(jupiter_key);
    let tokens = std::env::args().nth(1);
    let tokens = calibration::max_tokens(
        tokens
            .as_deref()
            .or(std::env::var("CALIBRATION_MAX_TOKENS").ok().as_deref()),
    );
    let onchain = calibration::onchain_loader_from_env().await;
    let stats = calibration::run_once(&db, &cg, &jupiter, onchain.as_ref(), tokens)
        .await
        .map_err(|error| format!("calibration: {error}"))?;
    if stats.accepted == 0 {
        return Err("no accepted samples in this run".to_owned());
    }
    Ok(())
}
