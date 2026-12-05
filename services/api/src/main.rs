use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use cashout_coingecko::CoinGeckoClient;
use cashout_engine::{ExitInput, PoolSnapshot, RiskFlags, estimate};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::collections::BTreeMap;
use std::env;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    coingecko: CoinGeckoClient,
}
#[derive(Debug, Serialize)]
struct ErrorBody {
    error: String,
    code: String,
}
struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
}
impl ApiError {
    fn bad_request(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
        }
    }
    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal_error",
            message: message.into(),
        }
    }
}
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(ErrorBody {
                error: self.message,
                code: self.code.to_owned(),
            }),
        )
            .into_response()
    }
}

#[derive(Deserialize)]
struct SizeQuery {
    size_usd: Option<f64>,
}
#[derive(Serialize)]
struct DeductionsResponse {
    stuck_usd: f64,
    fees_usd: f64,
    price_impact_usd: f64,
}
#[derive(Serialize)]
struct CurveResponse {
    mint: String,
    points: Vec<CurvePointResponse>,
}
#[derive(Serialize)]
struct CurvePointResponse {
    size_usd: f64,
    exit_usd: f64,
    haircut_pct: f64,
}
#[derive(Serialize)]
struct ExitResponse {
    mint: String,
    paper_usd: f64,
    exit_usd: f64,
    haircut_pct: f64,
    deductions: DeductionsResponse,
    max_clean_exit_usd: f64,
    curve: Vec<CurvePointResponse>,
    time_to_exit_hours: f64,
    slow_exit_take_home_usd: f64,
    confidence: u8,
    flags: RiskFlagsResponse,
}
#[derive(Serialize)]
struct RiskFlagsResponse {
    lp_removed_24h_pct: f64,
    thin_pool: bool,
    single_pool_dependence: bool,
    churn: bool,
    pool_age_under_3_days: bool,
    holder_concentration: bool,
    mint_authority_active: bool,
    freeze_authority_active: bool,
    tokenized_stock: bool,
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
fn validate_mint(mint: &str) -> Result<(), ApiError> {
    let decoded = bs58::decode(mint)
        .into_vec()
        .map_err(|_| ApiError::bad_request("invalid_mint", "mint must be base58"))?;
    if decoded.len() != 32 {
        return Err(ApiError::bad_request(
            "invalid_mint",
            "mint must be a 32 byte Solana public key",
        ));
    }
    Ok(())
}
fn requested_size(query: &SizeQuery) -> Result<f64, ApiError> {
    let size = query
        .size_usd
        .ok_or_else(|| ApiError::bad_request("missing_size", "size_usd is required"))?;
    if !size.is_finite() || !(0.0..=1_000_000_000.0).contains(&size) || size <= 0.0 {
        return Err(ApiError::bad_request(
            "invalid_size",
            "size_usd must be positive and at most 1 billion",
        ));
    }
    Ok(size)
}
fn risk_flags() -> RiskFlagsResponse {
    RiskFlagsResponse {
        lp_removed_24h_pct: 0.0,
        thin_pool: false,
        single_pool_dependence: false,
        churn: false,
        pool_age_under_3_days: false,
        holder_concentration: false,
        mint_authority_active: false,
        freeze_authority_active: false,
        tokenized_stock: false,
    }
}

async fn build_exit(state: &AppState, mint: &str, size: f64) -> Result<ExitResponse, ApiError> {
    validate_mint(mint)?;
    let token = state
        .coingecko
        .token("solana", mint)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let spot = token
        .data
        .attributes
        .price_usd
        .as_deref()
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| *value > 0.0)
        .ok_or_else(|| {
            ApiError::bad_request(
                "unpriced_token",
                "CoinGecko returned no positive token price",
            )
        })?;
    let pools = state
        .coingecko
        .top_pools("solana", mint)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let snapshots = pools
        .data
        .into_iter()
        .filter_map(|pool| {
            let reserve = pool
                .attributes
                .reserve_in_usd
                .as_deref()?
                .parse::<f64>()
                .ok()?;
            let volume = pool
                .attributes
                .volume_usd
                .as_ref()
                .and_then(|value| value.h24.as_deref())
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(0.0);
            Some(PoolSnapshot {
                reserve_usd: reserve,
                fee_bps: 30.0,
                effective_depth_factor: 1.0,
                volume_24h_usd: volume,
            })
        })
        .collect::<Vec<_>>();
    if snapshots.is_empty() {
        return Err(ApiError::bad_request(
            "no_pool_depth",
            "CoinGecko returned no usable pool depth",
        ));
    }
    let result = estimate(&ExitInput {
        spot_price_usd: spot,
        position_usd: size,
        pools: snapshots,
        flags: RiskFlags::default(),
    });
    Ok(ExitResponse {
        mint: mint.to_owned(),
        paper_usd: result.paper_usd,
        exit_usd: result.exit_usd,
        haircut_pct: result.haircut_pct,
        deductions: DeductionsResponse {
            stuck_usd: result.deductions.stuck_usd,
            fees_usd: result.deductions.fees_usd,
            price_impact_usd: result.deductions.price_impact_usd,
        },
        max_clean_exit_usd: result.max_clean_exit_usd,
        curve: result
            .curve
            .into_iter()
            .map(|point| CurvePointResponse {
                size_usd: point.size_usd,
                exit_usd: point.exit_usd,
                haircut_pct: point.haircut_pct,
            })
            .collect(),
        time_to_exit_hours: result.time_to_exit.hours,
        slow_exit_take_home_usd: result.time_to_exit.take_home_usd,
        confidence: result.confidence,
        flags: risk_flags(),
    })
}

async fn healthz() -> &'static str {
    "ok"
}
async fn token_exit(
    Path(mint): Path<String>,
    Query(query): Query<SizeQuery>,
    State(state): State<AppState>,
) -> Result<Json<ExitResponse>, ApiError> {
    let size = requested_size(&query)?;
    Ok(Json(build_exit(&state, &mint, size).await?))
}
async fn token_curve(
    Path(mint): Path<String>,
    Query(query): Query<SizeQuery>,
    State(state): State<AppState>,
) -> Result<Json<CurveResponse>, ApiError> {
    let size = requested_size(&query)?;
    let result = build_exit(&state, &mint, size).await?;
    Ok(Json(CurveResponse {
        mint: result.mint,
        points: result.curve,
    }))
}
async fn accuracy(State(state): State<AppState>) -> Result<Json<AccuracyResponse>, ApiError> {
    let rows = sqlx::query_as::<_, ErrorRow>("SELECT size_bucket, dex, error_bps FROM accuracy_samples WHERE accepted = TRUE ORDER BY quote_at DESC LIMIT 10000").fetch_all(&state.db).await.map_err(|error| ApiError::internal(error.to_string()))?;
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
    let summary = metric(&all);
    Ok(Json(AccuracyResponse {
        samples: all.len(),
        median_abs_error_bps: summary.median_abs_error_bps,
        p90_abs_error_bps: summary.p90_abs_error_bps,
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
async fn discovery(
    State(state): State<AppState>,
) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, String)>(
        "SELECT mint, symbol, name FROM tokens ORDER BY updated_at DESC LIMIT 50",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(rows.into_iter().map(|(mint, symbol, name)| serde_json::json!({ "mint": mint, "symbol": symbol, "name": name })).collect()))
}
async fn registry(State(state): State<AppState>) -> Result<Json<Vec<serde_json::Value>>, ApiError> {
    let rows = sqlx::query_as::<_, (String, String, i64, String)>("SELECT mint, signature, slot, updated_at::text FROM registry_updates ORDER BY updated_at DESC LIMIT 100").fetch_all(&state.db).await.map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(rows.into_iter().map(|(mint, signature, slot, updated_at)| serde_json::json!({ "mint": mint, "signature": signature, "slot": slot, "updated_at": updated_at })).collect()))
}
async fn docs() -> Json<serde_json::Value> {
    Json(
        serde_json::json!({ "openapi": "3.1.0", "info": { "title": "Cashout API", "version": "0.1.0" }, "paths": { "/healthz": {}, "/v1/token/{mint}/exit": {}, "/v1/token/{mint}/curve": {}, "/v1/accuracy": {}, "/v1/discovery": {}, "/v1/registry": {} } }),
    )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let database_url = env::var("DATABASE_URL")?;
    let cg_key = env::var("COINGECKO_API_KEY")?;
    let db = PgPool::connect(&database_url).await?;
    let state = AppState {
        db,
        coingecko: CoinGeckoClient::new(cg_key)
            .with_redis(
                &env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_owned()),
            )
            .await
            .unwrap_or_else(|_| {
                CoinGeckoClient::new(env::var("COINGECKO_API_KEY").unwrap_or_default())
            }),
    };
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/docs", get(docs))
        .route("/v1/token/{mint}/exit", get(token_exit))
        .route("/v1/token/{mint}/curve", get(token_curve))
        .route("/v1/accuracy", get(accuracy))
        .route("/v1/discovery", get(discovery))
        .route("/v1/registry", get(registry))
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
    #[test]
    fn rejects_non_solana_mints() {
        assert!(validate_mint("not-a-mint").is_err());
    }
}
