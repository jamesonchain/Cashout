use axum::{Json, Router, extract::State, routing::get};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use std::collections::BTreeMap;
use std::env;

#[derive(Clone)]
struct AppState {
    db: PgPool,
}
#[derive(FromRow)]
struct ErrorRow {
    size_bucket: String,
    dex: String,
    error_bps: i32,
}
#[derive(Serialize)]
struct Metric {
    count: usize,
    median_abs_error_bps: f64,
    p90_abs_error_bps: f64,
}
#[derive(Serialize)]
struct AccuracyResponse {
    samples: usize,
    median_abs_error_bps: f64,
    p90_abs_error_bps: f64,
    by_size_bucket: BTreeMap<String, Metric>,
    by_dex: BTreeMap<String, Metric>,
}

fn metric(values: &[f64]) -> Metric {
    if values.is_empty() {
        return Metric {
            count: 0,
            median_abs_error_bps: 0.0,
            p90_abs_error_bps: 0.0,
        };
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    Metric {
        count: sorted.len(),
        median_abs_error_bps: sorted[sorted.len() / 2],
        p90_abs_error_bps: sorted[((sorted.len() - 1) * 90) / 100],
    }
}

async fn healthz() -> &'static str {
    "ok"
}

async fn accuracy(
    State(state): State<AppState>,
) -> Result<Json<AccuracyResponse>, (axum::http::StatusCode, String)> {
    let rows = sqlx::query_as::<_, ErrorRow>("SELECT size_bucket, dex, error_bps FROM accuracy_samples WHERE accepted = TRUE ORDER BY quote_at DESC LIMIT 10000").fetch_all(&state.db).await.map_err(|error| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
    let all: Vec<f64> = rows.iter().map(|row| row.error_bps as f64).collect();
    let mut by_size: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut by_dex: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for row in rows {
        by_size
            .entry(row.size_bucket)
            .or_default()
            .push(row.error_bps as f64);
        by_dex
            .entry(row.dex)
            .or_default()
            .push(row.error_bps as f64);
    }
    Ok(Json(AccuracyResponse {
        samples: all.len(),
        median_abs_error_bps: metric(&all).median_abs_error_bps,
        p90_abs_error_bps: metric(&all).p90_abs_error_bps,
        by_size_bucket: by_size
            .into_iter()
            .map(|(key, values)| (key, metric(&values)))
            .collect(),
        by_dex: by_dex
            .into_iter()
            .map(|(key, values)| (key, metric(&values)))
            .collect(),
    }))
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let database_url = env::var("DATABASE_URL")?;
    let db = PgPool::connect(&database_url).await?;
    let state = AppState { db };
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/accuracy", get(accuracy))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metric_calculates_percentiles() {
        let result = metric(&[10.0, 20.0, 30.0, 40.0, 50.0]);
        assert_eq!(result.count, 5);
        assert_eq!(result.median_abs_error_bps, 30.0);
        assert_eq!(result.p90_abs_error_bps, 40.0);
    }
}
