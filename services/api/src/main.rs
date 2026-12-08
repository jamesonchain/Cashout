use axum::{
    Json, Router,
    extract::{
        ConnectInfo, Path, Query, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use base64::Engine;
use cashout_coingecko::CoinGeckoClient;
use cashout_engine::{ExitInput, PoolSnapshot, RiskFlags, estimate};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tracing::info;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    coingecko: CoinGeckoClient,
    http: reqwest::Client,
    helius_api_key: Option<String>,
    solana_rpc_url: String,
}
type RateLimiter = Arc<Mutex<HashMap<IpAddr, RateWindow>>>;
struct RateWindow {
    started: Instant,
    requests: u32,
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
#[derive(Debug, Serialize)]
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
    token_name: String,
    token_symbol: String,
    spot_price_usd: f64,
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
    pools: Vec<PoolSummaryResponse>,
    holder_count: Option<u64>,
    top_10_holder_share: Option<f64>,
}
#[derive(Serialize)]
struct PoolSummaryResponse {
    dex: String,
    pair: String,
    liquidity_usd: f64,
    volume_24h_usd: f64,
    depth_share_pct: f64,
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

#[derive(Debug, Clone, Serialize)]
struct WalletTokenResponse {
    mint: String,
    symbol: Option<String>,
    name: Option<String>,
    amount: f64,
    decimals: u8,
    paper_usd: f64,
    take_home_usd: f64,
    haircut_usd: f64,
    stuck_usd: f64,
    fees_usd: f64,
    price_impact_usd: f64,
    status: &'static str,
}
#[derive(Debug, Serialize)]
struct WalletResponse {
    address: String,
    paper_total_usd: f64,
    take_home_total_usd: f64,
    deductions: DeductionsResponse,
    dust_count: usize,
    unpriced_count: usize,
    trapped_positions: Vec<WalletTokenResponse>,
    tokens: Vec<WalletTokenResponse>,
    total_positions: usize,
    truncated_count: usize,
    source: &'static str,
}

#[derive(Debug, Clone)]
struct WalletHolding {
    mint: String,
    amount: f64,
    decimals: u8,
    symbol: Option<String>,
    name: Option<String>,
}

const SOL_MINT: &str = "So11111111111111111111111111111111111111112";
const USDC_MINT: &str = "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v";
const USDT_MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";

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
    last_run_at: Option<String>,
    period_start: Option<String>,
    period_end: Option<String>,
    samples_detail: Vec<AccuracySampleResponse>,
}
#[derive(Debug, Serialize, FromRow)]
struct AccuracySampleResponse {
    mint: String,
    size_usd: f64,
    predicted_exit_usd: f64,
    quoted_exit_usd: f64,
    error_bps: i32,
    dex: String,
    quote_at: String,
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
fn validate_wallet(address: &str) -> Result<(), ApiError> {
    let decoded = bs58::decode(address)
        .into_vec()
        .map_err(|_| ApiError::bad_request("invalid_wallet", "address must be base58"))?;
    if decoded.len() != 32 {
        return Err(ApiError::bad_request(
            "invalid_wallet",
            "address must be a 32 byte Solana public key",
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

#[derive(Deserialize)]
struct RpcAccountInfoResponse {
    result: Option<RpcAccountResult>,
}

#[derive(Deserialize)]
struct RpcAccountResult {
    value: Option<RpcAccountValue>,
}

#[derive(Deserialize)]
struct RpcAccountValue {
    data: (String, String),
}

async fn onchain_authorities(
    http: &reqwest::Client,
    rpc_url: &str,
    mint: &str,
) -> Option<(bool, bool)> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "cashout-authorities",
        "method": "getAccountInfo",
        "params": [mint, {"encoding": "base64"}]
    });
    let response = http
        .post(rpc_url)
        .json(&body)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<RpcAccountInfoResponse>()
        .await
        .ok()?;
    let data = response.result?.value?.data;
    if data.1 != "base64" {
        return None;
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.0)
        .ok()?;
    if bytes.len() < 82 {
        return None;
    }
    let mint_authority_active = u32::from_le_bytes(bytes[0..4].try_into().ok()?) != 0;
    let freeze_authority_active = u32::from_le_bytes(bytes[46..50].try_into().ok()?) != 0;
    Some((mint_authority_active, freeze_authority_active))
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
    let pool_summaries = pools
        .data
        .iter()
        .filter_map(|pool| {
            let liquidity = pool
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
            Some((pool.attributes.name.clone(), liquidity, volume))
        })
        .collect::<Vec<_>>();
    let total_liquidity = pool_summaries
        .iter()
        .map(|(_, liquidity, _)| *liquidity)
        .sum::<f64>();
    let summaries = pool_summaries
        .iter()
        .map(|(pair, liquidity, volume)| PoolSummaryResponse {
            dex: pair.split('/').next().unwrap_or("Indexed pool").to_owned(),
            pair: pair.clone(),
            liquidity_usd: *liquidity,
            volume_24h_usd: *volume,
            depth_share_pct: if total_liquidity > 0.0 {
                liquidity / total_liquidity * 100.0
            } else {
                0.0
            },
        })
        .collect::<Vec<_>>();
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
    let token_info = state.coingecko.token_info("solana", mint).await.ok();
    let top_10_holder_share = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.holders.as_ref())
        .and_then(|holders| holders.distribution_percentage.as_ref())
        .and_then(|distribution| distribution.top_10.as_deref())
        .and_then(|value| value.parse::<f64>().ok());
    let holder_count = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.holders.as_ref())
        .and_then(|holders| holders.count);
    let coingecko_mint_authority = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.mint_authority.as_ref())
        .is_some();
    let coingecko_freeze_authority = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.freeze_authority.as_ref())
        .is_some();
    let rpc_authorities = onchain_authorities(&state.http, &state.solana_rpc_url, mint).await;
    let (mint_authority_active, freeze_authority_active) = rpc_authorities
        .map(|(mint_active, freeze_active)| {
            (
                mint_active || coingecko_mint_authority,
                freeze_active || coingecko_freeze_authority,
            )
        })
        .unwrap_or((coingecko_mint_authority, coingecko_freeze_authority));
    let mut flags = risk_flags();
    flags.mint_authority_active = mint_authority_active;
    flags.freeze_authority_active = freeze_authority_active;
    Ok(ExitResponse {
        mint: mint.to_owned(),
        token_name: token.data.attributes.name,
        token_symbol: token.data.attributes.symbol,
        spot_price_usd: spot,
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
        flags,
        pools: summaries,
        holder_count,
        top_10_holder_share,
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

fn json_string(value: Option<&serde_json::Value>) -> Option<String> {
    value.and_then(|item| item.as_str().map(ToOwned::to_owned))
}

fn parse_das_assets(body: &serde_json::Value) -> Vec<WalletHolding> {
    body.get("items")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|asset| {
            asset
                .get("interface")
                .and_then(serde_json::Value::as_str)
                .map(|interface| interface.contains("Fungible"))
                .unwrap_or(false)
        })
        .filter_map(|asset| {
            let id = asset.get("id").and_then(serde_json::Value::as_str)?;
            let token_info = asset.get("token_info")?;
            let decimals = token_info
                .get("decimals")
                .and_then(serde_json::Value::as_u64)?
                .try_into()
                .ok()?;
            let raw_balance = token_info
                .get("balance")
                .and_then(serde_json::Value::as_u64)?;
            let scale = 10_f64.powi(i32::from(decimals));
            Some(WalletHolding {
                mint: id.to_owned(),
                amount: raw_balance as f64 / scale,
                decimals,
                symbol: json_string(token_info.get("symbol")),
                name: json_string(
                    asset
                        .get("content")
                        .and_then(|content| content.get("metadata"))
                        .and_then(|metadata| metadata.get("name")),
                ),
            })
        })
        .filter(|holding| holding.amount.is_finite() && holding.amount > 0.0)
        .collect()
}

fn parse_rpc_assets(body: &serde_json::Value) -> Vec<WalletHolding> {
    body.get("result")
        .and_then(|result| result.get("value"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|account| {
            let pubkey = account.get("pubkey").and_then(serde_json::Value::as_str)?;
            let info = account
                .get("account")?
                .get("data")?
                .get("parsed")?
                .get("info")?;
            let token_amount = info.get("tokenAmount")?;
            let amount = token_amount
                .get("uiAmount")
                .and_then(serde_json::Value::as_f64)?;
            let decimals = token_amount
                .get("decimals")
                .and_then(serde_json::Value::as_u64)?
                .try_into()
                .ok()?;
            let mint = info.get("mint").and_then(serde_json::Value::as_str)?;
            let _ = pubkey;
            Some(WalletHolding {
                mint: mint.to_owned(),
                amount,
                decimals,
                symbol: None,
                name: None,
            })
        })
        .filter(|holding| holding.amount.is_finite() && holding.amount > 0.0)
        .collect()
}

async fn fetch_wallet_holdings(
    state: &AppState,
    address: &str,
) -> Result<(Vec<WalletHolding>, &'static str), ApiError> {
    if let Some(key) = &state.helius_api_key {
        let mut page = 1_u64;
        let mut holdings = Vec::new();
        loop {
            let body = state
                .http
                .post(format!("https://mainnet.helius-rpc.com/?api-key={key}"))
                .json(&serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": "cashout-wallet",
                    "method": "getAssetsByOwner",
                    "params": {
                        "ownerAddress": address,
                        "page": page,
                        "limit": 1000,
                        "displayOptions": { "showFungible": true }
                    }
                }))
                .send()
                .await
                .map_err(|error| ApiError::internal(format!("Helius DAS request failed: {error}")))?
                .error_for_status()
                .map_err(|error| {
                    ApiError::internal(format!("Helius DAS returned an error: {error}"))
                })?
                .json::<serde_json::Value>()
                .await
                .map_err(|error| {
                    ApiError::internal(format!("invalid Helius DAS response: {error}"))
                })?;
            let page_items = parse_das_assets(&body);
            let count = page_items.len();
            holdings.extend(page_items);
            if count < 1000 {
                return Ok((holdings, "Helius DAS"));
            }
            page = page.saturating_add(1);
        }
    }
    let body = state
        .http
        .post(&state.solana_rpc_url)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": "cashout-wallet",
            "method": "getTokenAccountsByOwner",
            "params": [address, { "programId": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA" }, { "encoding": "jsonParsed" }]
        }))
        .send()
        .await
        .map_err(|error| ApiError::internal(format!("Solana RPC request failed: {error}")))?
        .error_for_status()
        .map_err(|error| ApiError::internal(format!("Solana RPC returned an error: {error}")))?
        .json::<serde_json::Value>()
        .await
        .map_err(|error| ApiError::internal(format!("invalid Solana RPC response: {error}")))?;
    Ok((parse_rpc_assets(&body), "Solana RPC"))
}

fn stable_or_sol(mint: &str) -> bool {
    matches!(mint, SOL_MINT | USDC_MINT | USDT_MINT)
}

async fn value_wallet_holding(
    state: &AppState,
    holding: WalletHolding,
    prices: &std::collections::HashMap<String, f64>,
) -> WalletTokenResponse {
    let spot = if stable_or_sol(&holding.mint) {
        if matches!(holding.mint.as_str(), USDC_MINT | USDT_MINT) {
            Some(1.0)
        } else {
            prices.get(SOL_MINT).copied()
        }
    } else {
        prices.get(&holding.mint).copied()
    };
    let paper = spot
        .filter(|price| price.is_finite() && *price > 0.0)
        .map(|price| price * holding.amount)
        .unwrap_or(0.0);
    if paper <= 0.0 {
        return WalletTokenResponse {
            mint: holding.mint,
            symbol: holding.symbol,
            name: holding.name,
            amount: holding.amount,
            decimals: holding.decimals,
            paper_usd: 0.0,
            take_home_usd: 0.0,
            haircut_usd: 0.0,
            stuck_usd: 0.0,
            fees_usd: 0.0,
            price_impact_usd: 0.0,
            status: "unpriced",
        };
    }
    if stable_or_sol(&holding.mint) {
        return WalletTokenResponse {
            mint: holding.mint,
            symbol: holding.symbol,
            name: holding.name,
            amount: holding.amount,
            decimals: holding.decimals,
            paper_usd: paper,
            take_home_usd: paper,
            haircut_usd: 0.0,
            stuck_usd: 0.0,
            fees_usd: 0.0,
            price_impact_usd: 0.0,
            status: "priced",
        };
    }
    match build_exit(state, &holding.mint, paper).await {
        Ok(exit) => WalletTokenResponse {
            mint: holding.mint,
            symbol: holding.symbol,
            name: holding.name,
            amount: holding.amount,
            decimals: holding.decimals,
            paper_usd: paper,
            take_home_usd: exit.exit_usd,
            haircut_usd: (paper - exit.exit_usd).max(0.0),
            stuck_usd: exit.deductions.stuck_usd,
            fees_usd: exit.deductions.fees_usd,
            price_impact_usd: exit.deductions.price_impact_usd,
            status: "priced",
        },
        Err(_) => WalletTokenResponse {
            mint: holding.mint,
            symbol: holding.symbol,
            name: holding.name,
            amount: holding.amount,
            decimals: holding.decimals,
            paper_usd: 0.0,
            take_home_usd: 0.0,
            haircut_usd: 0.0,
            stuck_usd: 0.0,
            fees_usd: 0.0,
            price_impact_usd: 0.0,
            status: "unpriced",
        },
    }
}

async fn wallet(
    Path(address): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_wallet(&address)?;
    let (mut holdings, source) = fetch_wallet_holdings(&state, &address).await?;
    let balance_body = state
        .http
        .post(&state.solana_rpc_url)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": "cashout-sol", "method": "getBalance", "params": [address] }))
        .send().await.map_err(|error| ApiError::internal(format!("Solana balance request failed: {error}")))?
        .json::<serde_json::Value>().await.map_err(|error| ApiError::internal(format!("invalid Solana balance response: {error}")))?;
    if let Some(lamports) = balance_body
        .get("result")
        .and_then(|result| result.get("value"))
        .and_then(serde_json::Value::as_u64)
    {
        holdings.push(WalletHolding {
            mint: SOL_MINT.to_owned(),
            amount: lamports as f64 / 1_000_000_000.0,
            decimals: 9,
            symbol: Some("SOL".to_owned()),
            name: Some("Solana".to_owned()),
        });
    }
    let mut mints: Vec<String> = holdings
        .iter()
        .filter(|holding| !stable_or_sol(&holding.mint))
        .map(|holding| holding.mint.clone())
        .collect();
    mints.push(SOL_MINT.to_owned());
    mints.sort();
    mints.dedup();
    let priced = state
        .coingecko
        .tokens_multi("solana", &mints)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let prices: std::collections::HashMap<String, f64> = priced
        .into_iter()
        .filter_map(|token| {
            token
                .attributes
                .price_usd
                .and_then(|price| price.parse::<f64>().ok())
                .map(|value| (token.attributes.address, value))
        })
        .collect();
    let mut tokens = Vec::new();
    let mut actual_dust = 0_usize;
    for holding in holdings {
        let preliminary = if stable_or_sol(&holding.mint) {
            holding.amount
        } else {
            holding.amount * prices.get(&holding.mint).copied().unwrap_or(0.0)
        };
        let is_unpriced = !stable_or_sol(&holding.mint) && !prices.contains_key(&holding.mint);
        if preliminary < 1.0 && !is_unpriced {
            actual_dust += 1;
            continue;
        }
        tokens.push(value_wallet_holding(&state, holding, &prices).await);
    }
    let unpriced_count = tokens
        .iter()
        .filter(|token| token.status == "unpriced")
        .count();
    let paper_total_usd: f64 = tokens.iter().map(|token| token.paper_usd).sum();
    let take_home_total_usd: f64 = tokens.iter().map(|token| token.take_home_usd).sum();
    let deductions = DeductionsResponse {
        stuck_usd: tokens.iter().map(|token| token.stuck_usd).sum(),
        fees_usd: tokens.iter().map(|token| token.fees_usd).sum(),
        price_impact_usd: tokens.iter().map(|token| token.price_impact_usd).sum(),
    };
    let total_positions = tokens.len();
    let mut trapped_positions = tokens.clone();
    trapped_positions.sort_by(|left, right| right.haircut_usd.total_cmp(&left.haircut_usd));
    trapped_positions.truncate(3);
    tokens.sort_by(|left, right| right.paper_usd.total_cmp(&left.paper_usd));
    let truncated_count = tokens.len().saturating_sub(50);
    tokens.truncate(50);
    Ok(Json(
        serde_json::to_value(WalletResponse {
            address,
            paper_total_usd,
            take_home_total_usd,
            deductions,
            dust_count: actual_dust,
            unpriced_count,
            trapped_positions,
            tokens,
            total_positions,
            truncated_count,
            source,
        })
        .map_err(|error| ApiError::internal(error.to_string()))?,
    ))
}

async fn token_stream(
    ws: WebSocketUpgrade,
    Path(mint): Path<String>,
    State(state): State<AppState>,
) -> Result<Response, ApiError> {
    validate_mint(&mint)?;
    Ok(ws.on_upgrade(move |socket| stream_token(socket, state.coingecko, mint)))
}

async fn stream_token(mut socket: WebSocket, coingecko: CoinGeckoClient, mint: String) {
    let connected = serde_json::json!({
        "type": "connected",
        "mint": mint,
        "source": "CoinGecko API",
        "poll_seconds": 5,
    });
    if socket
        .send(Message::Text(connected.to_string().into()))
        .await
        .is_err()
    {
        return;
    }
    let mut interval = tokio::time::interval(Duration::from_secs(5));
    interval.tick().await;
    loop {
        tokio::select! {
            message = socket.next() => {
                match message {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
            _ = interval.tick() => {
                let event = match coingecko.token("solana", &mint).await {
                    Ok(token) => serde_json::json!({
                        "type": "token_update",
                        "mint": mint,
                        "price_usd": token.data.attributes.price_usd,
                        "total_reserve_usd": token.data.attributes.total_reserve_in_usd,
                        "volume_24h_usd": token.data.attributes.volume_usd.and_then(|volume| volume.h24),
                        "last_trade_timestamp": token.data.attributes.last_trade_timestamp,
                        "source": "CoinGecko API",
                    }),
                    Err(_) => serde_json::json!({
                        "type": "error",
                        "code": "upstream_unavailable",
                        "message": "CoinGecko data is temporarily unavailable",
                    }),
                };
                if socket.send(Message::Text(event.to_string().into())).await.is_err() {
                    break;
                }
            }
        }
    }
}
async fn accuracy(State(state): State<AppState>) -> Result<Json<AccuracyResponse>, ApiError> {
    let detail = sqlx::query_as::<_, AccuracySampleResponse>("SELECT mint, size_usd::double precision AS size_usd, predicted_exit_usd::double precision AS predicted_exit_usd, quoted_exit_usd::double precision AS quoted_exit_usd, error_bps, dex, quote_at::text AS quote_at FROM accuracy_samples WHERE accepted = TRUE ORDER BY quote_at DESC LIMIT 10000").fetch_all(&state.db).await.map_err(|error| ApiError::internal(error.to_string()))?;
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
    let period_start = detail.iter().map(|sample| sample.quote_at.clone()).min();
    let period_end = detail.iter().map(|sample| sample.quote_at.clone()).max();
    let mut samples_detail = detail;
    samples_detail.sort_by_key(|sample| std::cmp::Reverse(sample.error_bps));
    samples_detail.truncate(10);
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
        last_run_at: samples_detail.first().map(|sample| sample.quote_at.clone()),
        period_start,
        period_end,
        samples_detail,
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
    let rows = sqlx::query_as::<_, (String, String, i64, String)>("SELECT mint, signature, slot, updated_at FROM (SELECT DISTINCT ON (mint) mint, signature, slot, updated_at::text AS updated_at, updated_at AS sort_at FROM registry_updates WHERE status = 'confirmed' ORDER BY mint, updated_at DESC) latest ORDER BY sort_at DESC LIMIT 100").fetch_all(&state.db).await.map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(rows.into_iter().map(|(mint, signature, slot, updated_at)| serde_json::json!({ "mint": mint, "signature": signature, "slot": slot, "updated_at": updated_at })).collect()))
}
async fn docs() -> Json<serde_json::Value> {
    Json(
        serde_json::json!({ "openapi": "3.1.0", "info": { "title": "Cashout API", "version": "0.1.0" }, "paths": { "/healthz": {}, "/v1/token/{mint}/exit": {}, "/v1/token/{mint}/curve": {}, "/v1/token/{mint}/stream": {}, "/v1/wallet/{address}": {}, "/v1/accuracy": {}, "/v1/discovery": {}, "/v1/registry": {} } }),
    )
}

async fn request_guard(
    State(limiter): State<RateLimiter>,
    ConnectInfo(remote): ConnectInfo<SocketAddr>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let ip = remote.ip();
    let now = Instant::now();
    let allowed = limiter
        .lock()
        .map(|mut windows| {
            let window = windows.entry(ip).or_insert(RateWindow {
                started: now,
                requests: 0,
            });
            if now.duration_since(window.started) >= Duration::from_secs(60) {
                window.started = now;
                window.requests = 0;
            }
            if window.requests >= 120 {
                false
            } else {
                window.requests += 1;
                true
            }
        })
        .unwrap_or(false);
    if !allowed {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ErrorBody {
                error: "request rate limit exceeded".to_owned(),
                code: "rate_limited".to_owned(),
            }),
        )
            .into_response();
    }
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let started = Instant::now();
    let response = next.run(request).await;
    info!(
        method = %method,
        path = %path,
        status = response.status().as_u16(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        client_ip = %ip,
        "http_request"
    );
    response
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter("cashout_api=info,tower_http=info")
        .try_init()
        .ok();
    let database_url = env::var("DATABASE_URL")?;
    let cg_key = env::var("COINGECKO_API_KEY")?;
    let db = PgPool::connect(&database_url).await?;
    sqlx::migrate!("../../migrations").run(&db).await?;
    let state = AppState {
        db,
        http: reqwest::Client::new(),
        helius_api_key: env::var("HELIUS_API_KEY")
            .ok()
            .filter(|value| !value.is_empty()),
        solana_rpc_url: env::var("SOLANA_RPC_URL")
            .unwrap_or_else(|_| "https://api.mainnet-beta.solana.com".to_owned()),
        coingecko: CoinGeckoClient::new(cg_key)
            .with_redis(
                &env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_owned()),
            )
            .await
            .unwrap_or_else(|_| {
                CoinGeckoClient::new(env::var("COINGECKO_API_KEY").unwrap_or_default())
            }),
    };
    let limiter = Arc::new(Mutex::new(HashMap::new()));
    let app = Router::new()
        .route("/healthz", get(healthz))
        .route("/docs", get(docs))
        .route("/v1/token/{mint}/exit", get(token_exit))
        .route("/v1/token/{mint}/curve", get(token_curve))
        .route("/v1/token/{mint}/stream", get(token_stream))
        .route("/v1/wallet/{address}", get(wallet))
        .route("/v1/accuracy", get(accuracy))
        .route("/v1/discovery", get(discovery))
        .route("/v1/registry", get(registry))
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(limiter, request_guard))
        // Public read only API: the web app and third party builders call it from browsers.
        // GET only, no credentials, so any origin may read it.
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::Any)
                .allow_methods([axum::http::Method::GET]),
        );
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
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
    #[test]
    fn validates_wallet_public_keys() {
        assert!(validate_wallet(&bs58::encode([7_u8; 32]).into_string()).is_ok());
        assert!(validate_wallet("not-a-wallet").is_err());
    }
    #[test]
    fn parses_fungible_das_assets_and_ignores_nfts() {
        let body = serde_json::json!({
            "items": [
                {"id": "Mint111111111111111111111111111111111111111", "interface": "FungibleToken", "token_info": {"balance": 1250000, "decimals": 6, "symbol": "USD"}},
                {"id": "Nft1111111111111111111111111111111111111111", "interface": "V1_NFT", "token_info": {"balance": 1, "decimals": 0}}
            ]
        });
        let assets = parse_das_assets(&body);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].amount, 1.25);
        assert_eq!(assets[0].symbol.as_deref(), Some("USD"));
    }
}
