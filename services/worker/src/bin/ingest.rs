//! One pool snapshot ingest pass. Runs migrations first.

use cashout_worker::ingest;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<(), String> {
    dotenvy::dotenv().ok();
    let database_url =
        std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL is not set".to_owned())?;
    let db = PgPoolOptions::new()
        .max_connections(3)
        .connect(&database_url)
        .await
        .map_err(|_| "database connection failed".to_owned())?;
    sqlx::migrate!("../../migrations")
        .run(&db)
        .await
        .map_err(|error| format!("migration: {error}"))?;
    let client = ingest::client_from_env().await?;
    let stats = ingest::run_once(&db, &client, ingest::max_tokens_from_env())
        .await
        .map_err(|error| error.to_string())?;
    if stats.stopped_on_rate_limit {
        return Err("stopped: CoinGecko rate limit held after retries".to_owned());
    }
    Ok(())
}
