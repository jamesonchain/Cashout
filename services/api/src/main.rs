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
use cashout_engine::{
    ExitInput, PoolSnapshot, RiskFlags, detailed_curve, estimate, largest_clean_exit_usd,
    simulator_max_usd,
};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use stats::{Metric, metric};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tracing::info;

mod breakdown;
mod market;
mod onchain;
mod pool_accounts;
mod stats;
mod wallet_cache;

#[derive(Clone)]
struct AppState {
    db: PgPool,
    coingecko: CoinGeckoClient,
    http: reqwest::Client,
    helius_api_key: Option<String>,
    solana_rpc_url: String,
    /// Devnet RPC for registry reads. Never sent to clients.
    registry_rpc_url: String,
    registry_cache: Arc<tokio::sync::Mutex<Option<(Instant, serde_json::Value)>>>,
    wallet_cache: Arc<wallet_cache::WalletCache>,
    /// Reads concentrated pools from their accounts over SOLANA_RPC_URL.
    pool_loader: Arc<cashout_clmm::rpc::RpcLoader<pool_accounts::RedisAccounts>>,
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
    fn not_found(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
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
        // Upstream error text can carry URLs or database detail. Log it, never return it.
        let message = if self.status.is_server_error() {
            tracing::warn!(code = self.code, detail = %self.message, "request failed");
            "The data service could not complete this request.".to_owned()
        } else {
            self.message
        };
        (
            self.status,
            Json(ErrorBody {
                error: message,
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
    stuck_usd: f64,
    fees_usd: f64,
    price_impact_usd: f64,
}
#[derive(Serialize)]
struct HolderDistributionResponse {
    top_10: Option<f64>,
    rank_11_20: Option<f64>,
    rank_21_40: Option<f64>,
    rest: Option<f64>,
}
const CURVE_MIN_USD: f64 = 10.0;
const CURVE_POINTS: usize = 64;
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
    /// Clean exit limit for the requested size; never above that size.
    max_clean_exit_usd: f64,
    /// Largest sale that keeps at least 98 percent of spot, for any size.
    largest_clean_exit_usd: f64,
    total_liquidity_usd: f64,
    curve_min_usd: f64,
    curve_max_usd: f64,
    /// Log spaced points from curve_min_usd to curve_max_usd with deductions at each size.
    curve: Vec<CurvePointResponse>,
    time_to_exit_hours: f64,
    slow_exit_take_home_usd: f64,
    hourly_slice_usd: f64,
    confidence: u8,
    flags: market::Flags,
    pools: Vec<market::PoolSummary>,
    holder_count: Option<u64>,
    top_10_holder_share: Option<f64>,
    holder_distribution: Option<HolderDistributionResponse>,
    /// Pools listed with a reserve but read as empty onchain, and why; they count as no depth.
    dropped_pools: Vec<DroppedPool>,
    /// Whether the sale reaches dollars directly, through another token, or both.
    exit_route: ExitRoute,
    two_hop_route: Option<TwoHopRoute>,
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
    /// Set when the holding was valued through another token.
    #[serde(skip_serializing_if = "Option::is_none")]
    exit_route: Option<ExitRoute>,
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
    /// Holdings not valued in this response: beyond the top 50 by value or over the time budget.
    /// Their value is not in the totals.
    skipped: Vec<SkippedHolding>,
    source: &'static str,
}

#[derive(Debug, Clone, Serialize)]
struct SkippedHolding {
    mint: String,
    symbol: Option<String>,
    reason: &'static str,
}

const WALLET_MAX_VALUED: usize = 50;
const WALLET_CONCURRENCY: usize = 8;
const WALLET_HOLDING_TIMEOUT: Duration = Duration::from_secs(5);
const WALLET_BUDGET: Duration = Duration::from_secs(20);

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
    model_version: String,
}

/// The model that makes the payslip estimates now. Older versions stay in the data for comparison.
const LIVE_MODEL: &str = "v4-onchain-pools";

#[derive(Serialize)]
struct LiveModelScore {
    model: &'static str,
    #[serde(flatten)]
    metric: Metric,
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
    /// One page of accepted samples, oldest first within the page; the newest page by default.
    samples_detail: Vec<AccuracySampleResponse>,
    /// Pass as `before` for the next, older page; null on the last page.
    next_cursor: Option<i64>,
    /// Distinct tokens and UTC days across every accepted sample.
    token_count: i64,
    day_count: i64,
    /// The ten largest errors, shown openly.
    worst_samples: Vec<AccuracySampleResponse>,
    /// The twenty most recent accepted samples, newest first.
    latest_samples: Vec<AccuracySampleResponse>,
    rejected_samples: i64,
    /// Median and p90 for the live model only; the top level figures cover every model.
    live_model: LiveModelScore,
    /// Count of rejected samples per recorded reason.
    rejection_reasons: BTreeMap<String, i64>,
}
#[derive(Debug, Clone, Serialize, FromRow)]
struct AccuracySampleResponse {
    id: i64,
    mint: String,
    symbol: Option<String>,
    size_usd: f64,
    predicted_exit_usd: f64,
    quoted_exit_usd: f64,
    error_bps: i32,
    dex: String,
    quote_at: String,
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

/// Dollar exit curves for the deepest concentrated exit pools, simulated on their live accounts
/// (Phase 2 v3). A pool that cannot be read keeps the constant product curve, with a log line.
async fn onchain_curves(
    state: &AppState,
    mint: &str,
    decimals: u8,
    spot: f64,
    pools: &[&cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>],
) -> OnchainPools {
    let mut ranked: Vec<_> = pools
        .iter()
        .filter(|pool| {
            let dex = pool
                .relationships
                .as_ref()
                .and_then(|value| value.dex_id())
                .unwrap_or_default();
            pool_accounts::ONCHAIN_DEX_IDS.contains(&dex)
        })
        .filter_map(|pool| {
            parse_number(pool.attributes.reserve_in_usd.as_deref()).map(|reserve| (reserve, *pool))
        })
        .collect();
    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));
    let now = chrono::Utc::now().timestamp();
    let loads = ranked
        .into_iter()
        .take(pool_accounts::ONCHAIN_POOLS_PER_TOKEN)
        .filter_map(|(_, pool)| {
            let relationships = pool.relationships.as_ref()?;
            let (base, quote) = (relationships.base_mint()?, relationships.quote_mint()?);
            let (other, other_price) = if base == mint {
                (quote, pool.attributes.quote_token_price_usd.as_deref())
            } else {
                (base, pool.attributes.base_token_price_usd.as_deref())
            };
            let other_price = parse_number(other_price)?;
            let side = pool_accounts::PoolSide {
                address: &pool.attributes.address,
                other_mint: other,
                other_price_usd: other_price,
            };
            Some(async move {
                (
                    pool.attributes.address.clone(),
                    pool_accounts::dollar_curve(
                        &state.pool_loader,
                        side,
                        mint,
                        decimals,
                        spot,
                        now,
                    )
                    .await,
                )
            })
        });
    let mut found_pools = OnchainPools::default();
    for (address, result) in futures_util::future::join_all(loads).await {
        match result {
            Ok(found) => {
                found_pools.curves.insert(address, found);
            }
            Err(cashout_clmm::rpc::CurveError::Empty(reason)) => {
                tracing::info!(pool = %address, %reason, "dropped an empty pool");
                found_pools.dropped.push(DroppedPool {
                    pool_address: address,
                    reason,
                });
            }
            Err(error) => {
                tracing::warn!(pool = %address, %error, "onchain pool model failed; using constant product")
            }
        }
    }
    found_pools
}

/// How a payslip's sale reaches dollars.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ExitRoute {
    /// Only pools that pay out SOL, USDC or USDT.
    Direct,
    /// Only through another token: token to that token, then that token to SOL or dollars.
    TwoHop,
    /// Both; the router splits the sale between them.
    DirectAndTwoHop,
}

/// The two hop route a payslip used, when it used one.
#[derive(Debug, Clone, Serialize)]
struct TwoHopRoute {
    via_mint: String,
    first_pool: String,
    second_pool: String,
}

/// A two hop exit for `mint`: its deepest supported pool into another token, then that token's
/// deepest supported pool into SOL, USDC or USDT, simulated on both pools' accounts. Tried when
/// that other pool is deeper than all the direct exit pools together.
async fn two_hop_exit(
    state: &AppState,
    mint: &str,
    decimals: u8,
    spot: f64,
    pools: &[cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>],
    direct_depth_usd: f64,
) -> Option<(PoolSnapshot, TwoHopRoute)> {
    let supported = |pool: &cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>| {
        let dex = pool
            .relationships
            .as_ref()
            .and_then(|value| value.dex_id())
            .unwrap_or_default();
        pool_accounts::ONCHAIN_DEX_IDS.contains(&dex)
    };
    let other_side = |pool: &cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>,
                      own: &str|
     -> Option<(String, Option<String>)> {
        let relationships = pool.relationships.as_ref()?;
        let (base, quote) = (relationships.base_mint()?, relationships.quote_mint()?);
        if base == own {
            Some((
                quote.to_owned(),
                pool.attributes.quote_token_price_usd.clone(),
            ))
        } else if quote == own {
            Some((
                base.to_owned(),
                pool.attributes.base_token_price_usd.clone(),
            ))
        } else {
            None
        }
    };
    let (first, middle, first_reserve) = pools
        .iter()
        .filter(|pool| !is_exit_pool(mint, pool) && supported(pool))
        .filter_map(|pool| {
            let (middle, _) = other_side(pool, mint)?;
            let reserve = parse_number(pool.attributes.reserve_in_usd.as_deref())?;
            (middle != mint).then_some((pool, middle, reserve))
        })
        .max_by(|left, right| left.2.total_cmp(&right.2))?;
    if first_reserve <= direct_depth_usd {
        return None;
    }
    let middle_pools = state.coingecko.top_pools("solana", &middle).await.ok()?;
    let (second, exit_mint, exit_price) = middle_pools
        .data
        .iter()
        .filter(|pool| is_exit_pool(&middle, pool) && supported(pool))
        .filter_map(|pool| {
            let (exit, price) = other_side(pool, &middle)?;
            Some((
                pool,
                exit,
                parse_number(price.as_deref())?,
                parse_number(pool.attributes.reserve_in_usd.as_deref())?,
            ))
        })
        .max_by(|left, right| left.3.total_cmp(&right.3))
        .map(|(pool, exit, price, _)| (pool, exit, price))?;
    let now = chrono::Utc::now().timestamp();
    let result = pool_accounts::two_hop_curve(
        &state.pool_loader,
        mint,
        decimals,
        spot,
        pool_accounts::Hop {
            address: &first.attributes.address,
            receive_mint: &middle,
        },
        pool_accounts::Hop {
            address: &second.attributes.address,
            receive_mint: &exit_mint,
        },
        exit_price,
        now,
    )
    .await;
    match result {
        Ok((curve, fee_bps)) => Some((
            PoolSnapshot {
                reserve_usd: first_reserve,
                fee_bps,
                effective_depth_factor: 1.0,
                volume_24h_usd: parse_number(
                    first
                        .attributes
                        .volume_usd
                        .as_ref()
                        .and_then(|value| value.h24.as_deref()),
                )
                .unwrap_or(0.0),
                exit_curve: Some(Arc::new(curve)),
            },
            TwoHopRoute {
                via_mint: middle,
                first_pool: first.attributes.address.clone(),
                second_pool: second.attributes.address.clone(),
            },
        )),
        Err(error) => {
            tracing::info!(%mint, %error, "two hop exit not used");
            None
        }
    }
}

/// Simulated curves by pool address, and the pools read as empty, which count as no depth.
#[derive(Default)]
struct OnchainPools {
    curves: HashMap<String, (Vec<(f64, f64)>, f64)>,
    dropped: Vec<DroppedPool>,
}

impl OnchainPools {
    fn is_dropped(&self, address: &str) -> bool {
        self.dropped.iter().any(|pool| pool.pool_address == address)
    }
}

/// A pool CoinGecko lists with a reserve, left out because its live accounts hold no usable depth.
#[derive(Debug, Clone, Serialize)]
struct DroppedPool {
    pool_address: String,
    reason: String,
}

/// True when selling `mint` into this pool pays out SOL, USDC or USDT. Pools without pairing
/// data are kept. Pools against other tokens, such as launch curves quoted in the token, hold
/// reserves in dollar terms but are not a cash exit (Phase 2 calibration: median error 136 to
/// 80 bps and p90 2,227 to 664 bps on the same 649 quotes).
fn is_exit_pool(
    mint: &str,
    pool: &cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>,
) -> bool {
    let relationships = pool.relationships.as_ref();
    match (
        relationships.and_then(|value| value.base_mint()),
        relationships.and_then(|value| value.quote_mint()),
    ) {
        (Some(base), Some(quote)) => cashout_engine::pairs::is_exit_pool(mint, base, quote),
        _ => true,
    }
}

fn parse_number(value: Option<&str>) -> Option<f64> {
    value
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|number| number.is_finite())
}

/// CoinGecko's token record and its positive spot price, with the API's error codes.
async fn priced_token(
    state: &AppState,
    mint: &str,
) -> Result<
    (
        cashout_coingecko::ApiResponse<
            cashout_coingecko::Resource<cashout_coingecko::TokenAttributes>,
        >,
        f64,
    ),
    ApiError,
> {
    validate_mint(mint)?;
    let token = state
        .coingecko
        .token("solana", mint)
        .await
        .map_err(|error| match error {
            cashout_coingecko::ClientError::Http(404) => ApiError::not_found(
                "unknown_token",
                "CoinGecko does not list this token on Solana",
            ),
            other => ApiError::internal(other.to_string()),
        })?;
    let spot = parse_number(token.data.attributes.price_usd.as_deref())
        .filter(|value| *value > 0.0)
        .ok_or_else(|| {
            ApiError::bad_request(
                "unpriced_token",
                "CoinGecko returned no positive token price",
            )
        })?;
    Ok((token, spot))
}

#[derive(Serialize)]
struct TokenSummaryResponse {
    mint: String,
    token_name: String,
    token_symbol: String,
    spot_price_usd: f64,
}

/// Name, symbol and spot price only: one cached CoinGecko call, so a page header can render
/// before the exit curve, which also reads pools and holders.
async fn token_summary(
    Path(mint): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<TokenSummaryResponse>, ApiError> {
    let (token, spot) = priced_token(&state, &mint).await?;
    Ok(Json(TokenSummaryResponse {
        mint,
        token_name: token.data.attributes.name,
        token_symbol: token.data.attributes.symbol,
        spot_price_usd: spot,
    }))
}

async fn build_exit(state: &AppState, mint: &str, size: f64) -> Result<ExitResponse, ApiError> {
    let (token, spot) = priced_token(state, mint).await?;
    let pools = state
        .coingecko
        .top_pools("solana", mint)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let pool_facts = pools
        .data
        .iter()
        .filter(|pool| is_exit_pool(mint, pool))
        .filter_map(|pool| {
            let liquidity = parse_number(pool.attributes.reserve_in_usd.as_deref())?;
            Some(market::PoolFacts {
                address: pool.attributes.address.clone(),
                dex: pool
                    .relationships
                    .as_ref()
                    .and_then(|relationships| relationships.dex_id())
                    .unwrap_or("unknown")
                    .to_owned(),
                pair: pool.attributes.name.clone(),
                liquidity_usd: liquidity,
                volume_24h_usd: parse_number(
                    pool.attributes
                        .volume_usd
                        .as_ref()
                        .and_then(|value| value.h24.as_deref()),
                )
                .unwrap_or(0.0),
                created_at: pool.attributes.pool_created_at.clone(),
            })
        })
        .collect::<Vec<_>>();
    let exit_resources: Vec<_> = pools
        .data
        .iter()
        .filter(|pool| is_exit_pool(mint, pool))
        .collect();
    let curves = onchain_curves(
        state,
        mint,
        token.data.attributes.decimals,
        spot,
        &exit_resources,
    )
    .await;
    let pool_facts: Vec<_> = pool_facts
        .into_iter()
        .filter(|pool| !curves.is_dropped(&pool.address))
        .collect();
    let mut snapshots = pool_facts
        .iter()
        .map(|pool| {
            let simulated = curves.curves.get(&pool.address);
            PoolSnapshot {
                reserve_usd: pool.liquidity_usd,
                fee_bps: simulated.map_or(30.0, |(_, fee)| *fee),
                effective_depth_factor: 1.0,
                volume_24h_usd: pool.volume_24h_usd,
                exit_curve: simulated.map(|(curve, _)| Arc::new(curve.clone())),
            }
        })
        .collect::<Vec<_>>();
    let direct_depth: f64 = snapshots.iter().map(|pool| pool.reserve_usd).sum();
    let two_hop = two_hop_exit(
        state,
        mint,
        token.data.attributes.decimals,
        spot,
        &pools.data,
        direct_depth,
    )
    .await;
    let exit_route = match (snapshots.is_empty(), two_hop.is_some()) {
        (_, false) => ExitRoute::Direct,
        (true, true) => ExitRoute::TwoHop,
        (false, true) => ExitRoute::DirectAndTwoHop,
    };
    let two_hop_route = two_hop.map(|(snapshot, route)| {
        snapshots.push(snapshot);
        route
    });
    if snapshots.is_empty() {
        return Err(ApiError::bad_request(
            "no_pool_depth",
            "CoinGecko returned no usable pool depth",
        ));
    }
    let token_info = state.coingecko.token_info("solana", mint).await.ok();
    let holders = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.holders.as_ref());
    let distribution = holders.and_then(|holders| holders.distribution_percentage.as_ref());
    let holder_distribution = distribution.map(|value| HolderDistributionResponse {
        top_10: parse_number(value.top_10.as_deref()),
        rank_11_20: parse_number(value.rank_11_20.as_deref()),
        rank_21_40: parse_number(value.rank_21_40.as_deref()),
        rest: parse_number(value.rest.as_deref()),
    });
    let top_10_holder_share = holder_distribution.as_ref().and_then(|value| value.top_10);
    let holder_count = holders.and_then(|holders| holders.count);
    let categories = token_info
        .as_ref()
        .and_then(|value| value.data.attributes.categories.clone())
        .unwrap_or_default();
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
    let flags = market::compute_flags(&market::FlagInputs {
        pools: &pool_facts,
        now: chrono::Utc::now(),
        top_10_holder_share,
        categories: &categories,
        mint_authority_active,
        freeze_authority_active,
    });
    let engine_flags = RiskFlags {
        lp_removed_24h_pct: flags.lp_removed_24h_pct.unwrap_or(0.0),
        thin_pool: flags.thin_pool,
        single_pool_dependence: flags.single_pool_dependence,
        churn: flags.churn,
        pool_age_under_3_days: flags.pool_age_under_3_days,
        holder_concentration: flags.holder_concentration.unwrap_or(false),
        mint_authority_active: flags.mint_authority_active,
        freeze_authority_active: flags.freeze_authority_active,
        tokenized_stock: flags.tokenized_stock,
    };
    let result = estimate(&ExitInput {
        spot_price_usd: spot,
        position_usd: size,
        pools: snapshots.clone(),
        flags: engine_flags,
    });
    let curve_max_usd = simulator_max_usd(&snapshots).max(size);
    let curve = detailed_curve(&snapshots, spot, CURVE_MIN_USD, curve_max_usd, CURVE_POINTS)
        .into_iter()
        .map(|point| CurvePointResponse {
            size_usd: point.size_usd,
            exit_usd: point.exit_usd,
            haircut_pct: point.haircut_pct,
            stuck_usd: point.deductions.stuck_usd,
            fees_usd: point.deductions.fees_usd,
            price_impact_usd: point.deductions.price_impact_usd,
        })
        .collect();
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
        largest_clean_exit_usd: largest_clean_exit_usd(&snapshots, spot),
        total_liquidity_usd: market::total_liquidity(&pool_facts),
        curve_min_usd: CURVE_MIN_USD,
        curve_max_usd,
        curve,
        time_to_exit_hours: result.time_to_exit.hours,
        slow_exit_take_home_usd: result.time_to_exit.take_home_usd,
        hourly_slice_usd: result.time_to_exit.hourly_slice_usd,
        confidence: result.confidence,
        flags,
        pools: market::summarize_pools(&pool_facts),
        holder_count,
        top_10_holder_share,
        holder_distribution,
        dropped_pools: curves.dropped,
        exit_route,
        two_hop_route,
    })
}

#[derive(Serialize, FromRow)]
struct KeeperStatus {
    authority: String,
    balance_lamports: i64,
    min_balance_lamports: i64,
    low_balance: bool,
    last_cycle_at: String,
    tracked: i32,
    planned: i32,
    skipped_unchanged: i32,
    confirmed: i32,
    failed: i32,
    transactions: i32,
    priority_fee_micro_lamports: i64,
    last_error: Option<String>,
    /// Seconds between the last cycle and the database clock, so the API host clock does not matter.
    seconds_since_last_cycle: i64,
}

/// A keeper cycle older than this marks the keeper stale. Three missed five minute cycles.
const KEEPER_STALE_AFTER_SECONDS: i64 = 15 * 60;

async fn keeper_status(db: &PgPool) -> Option<KeeperStatus> {
    sqlx::query_as::<_, KeeperStatus>("SELECT authority, balance_lamports, min_balance_lamports, low_balance, last_cycle_at::text AS last_cycle_at, tracked, planned, skipped_unchanged, confirmed, failed, transactions, priority_fee_micro_lamports, last_error, GREATEST(0, EXTRACT(EPOCH FROM now() - last_cycle_at))::bigint AS seconds_since_last_cycle FROM keeper_status WHERE id = 1")
        .fetch_optional(db)
        .await
        .ok()
        .flatten()
}

/// Always 200 while the API runs, so a stopped keeper never restarts the API. The keeper's
/// state is reported in the body: last cycle time, last failed count, balance and a stale flag.
async fn healthz(State(state): State<AppState>) -> Json<serde_json::Value> {
    let mut body = health_body(keeper_status(&state.db).await.as_ref());
    if let Some(counts) = keeper_attempts_last_7_days(&state.db).await {
        body["keeper_last_7_days"] = serde_json::json!(counts);
    }
    Json(body)
}

/// Keeper update attempts in the last 7 days, one per token per cycle, by outcome.
#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize)]
struct AttemptCounts {
    confirmed: i64,
    failed: i64,
}

fn attempt_counts(rows: &[(String, i64)]) -> AttemptCounts {
    rows.iter()
        .fold(AttemptCounts::default(), |mut counts, (status, count)| {
            match status.as_str() {
                "confirmed" => counts.confirmed += count,
                "failed" => counts.failed += count,
                _ => {}
            }
            counts
        })
}

async fn keeper_attempts_last_7_days(db: &PgPool) -> Option<AttemptCounts> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT status, count(*) FROM registry_updates WHERE updated_at > now() - interval '7 days' GROUP BY status",
    )
    .fetch_all(db)
    .await
    .ok()?;
    Some(attempt_counts(&rows))
}

fn health_body(keeper: Option<&KeeperStatus>) -> serde_json::Value {
    let Some(status) = keeper else {
        return serde_json::json!({
            "status": "ok",
            "warnings": ["keeper has never reported a cycle"],
            "keeper": {
                "state": "never_ran",
                "stale": true,
                "last_cycle_at": null,
                "seconds_since_last_cycle": null,
                "last_failed": null,
                "balance_sol": null,
            },
        });
    };
    let stale = status.seconds_since_last_cycle > KEEPER_STALE_AFTER_SECONDS;
    let mut warnings = Vec::new();
    if stale {
        warnings.push("keeper has not completed a cycle in 15 minutes".to_owned());
    }
    if status.low_balance {
        warnings.push("keeper balance is low; registry updates are paused".to_owned());
    }
    if status.failed > 0 {
        warnings.push(format!(
            "last keeper cycle had {} failed updates",
            status.failed
        ));
    }
    let keeper_state = if stale {
        "stale"
    } else if status.low_balance {
        "low_balance"
    } else if status.failed > 0 {
        "degraded"
    } else {
        "ok"
    };
    serde_json::json!({
        "status": "ok",
        "warnings": warnings,
        "keeper": {
            "state": keeper_state,
            "stale": stale,
            "last_cycle_at": status.last_cycle_at,
            "seconds_since_last_cycle": status.seconds_since_last_cycle,
            "last_failed": status.failed,
            "balance_sol": status.balance_lamports as f64 / 1e9,
            "min_balance_sol": status.min_balance_lamports as f64 / 1e9,
            "low_balance": status.low_balance,
            "authority": status.authority,
            "tracked": status.tracked,
            "planned": status.planned,
            "skipped_unchanged": status.skipped_unchanged,
            "confirmed": status.confirmed,
            "transactions": status.transactions,
            "priority_fee_micro_lamports": status.priority_fee_micro_lamports,
            "last_error": status.last_error,
        },
    })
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

/// Raw item count on a DAS page, before filtering, for pagination.
fn das_page_len(body: &serde_json::Value) -> usize {
    das_items(body).map_or(0, Vec::len)
}

/// DAS answers as JSON-RPC, so items sit under `result`. Top level `items` is accepted too.
fn das_items(body: &serde_json::Value) -> Option<&Vec<serde_json::Value>> {
    body.get("result")
        .and_then(|result| result.get("items"))
        .or_else(|| body.get("items"))
        .and_then(serde_json::Value::as_array)
}

fn parse_das_assets(body: &serde_json::Value) -> Vec<WalletHolding> {
    das_items(body)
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
                symbol: json_string(token_info.get("symbol")).or_else(|| {
                    json_string(
                        asset
                            .get("content")
                            .and_then(|content| content.get("metadata"))
                            .and_then(|metadata| metadata.get("symbol")),
                    )
                }),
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
                .map_err(|error| {
                    ApiError::internal(format!(
                        "Helius DAS request failed: {}",
                        error.without_url()
                    ))
                })?
                .error_for_status()
                .map_err(|error| {
                    ApiError::internal(format!(
                        "Helius DAS returned an error: {}",
                        error.without_url()
                    ))
                })?
                .json::<serde_json::Value>()
                .await
                .map_err(|error| {
                    ApiError::internal(format!(
                        "invalid Helius DAS response: {}",
                        error.without_url()
                    ))
                })?;
            let count = das_page_len(&body);
            holdings.extend(parse_das_assets(&body));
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
        .map_err(|error| ApiError::internal(format!("Solana RPC request failed: {}", error.without_url())))?
        .error_for_status()
        .map_err(|error| ApiError::internal(format!("Solana RPC returned an error: {}", error.without_url())))?
        .json::<serde_json::Value>()
        .await
        .map_err(|error| ApiError::internal(format!("invalid Solana RPC response: {}", error.without_url())))?;
    Ok((parse_rpc_assets(&body), "Solana RPC"))
}

/// The three priced positions that lose the most to the market. Unpriced and untouched
/// positions are never listed as trapped.
fn trapped(tokens: &[WalletTokenResponse]) -> Vec<WalletTokenResponse> {
    let mut list = tokens
        .iter()
        .filter(|token| token.status == "priced" && token.haircut_usd > 0.0)
        .cloned()
        .collect::<Vec<_>>();
    list.sort_by(|left, right| right.haircut_usd.total_cmp(&left.haircut_usd));
    list.truncate(3);
    list
}

fn stable_or_sol(mint: &str) -> bool {
    matches!(mint, SOL_MINT | USDC_MINT | USDT_MINT)
}

/// The payslip only needs the deductions for one size, so the wallet path skips token info,
/// the mainnet authority check and the 64 point curve that the token page uses.
async fn wallet_exit(
    state: &AppState,
    mint: &str,
    decimals: u8,
    spot: f64,
    paper: f64,
) -> Result<(cashout_engine::ExitResult, ExitRoute), ApiError> {
    let pools = state
        .coingecko
        .top_pools("solana", mint)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let exits: Vec<_> = pools
        .data
        .iter()
        .filter(|pool| is_exit_pool(mint, pool))
        .collect();
    // The live model (v4): the deepest supported pools are simulated on their accounts.
    let curves = onchain_curves(state, mint, decimals, spot, &exits).await;
    let snapshots = exits
        .iter()
        .filter(|pool| !curves.is_dropped(&pool.attributes.address))
        .filter_map(|pool| {
            let reserve = parse_number(pool.attributes.reserve_in_usd.as_deref())?;
            let simulated = curves.curves.get(&pool.attributes.address);
            Some(PoolSnapshot {
                reserve_usd: reserve,
                fee_bps: simulated.map_or(30.0, |(_, fee)| *fee),
                effective_depth_factor: 1.0,
                volume_24h_usd: parse_number(
                    pool.attributes
                        .volume_usd
                        .as_ref()
                        .and_then(|value| value.h24.as_deref()),
                )
                .unwrap_or(0.0),
                exit_curve: simulated.map(|(curve, _)| Arc::new(curve.clone())),
            })
        })
        .collect::<Vec<_>>();
    let mut snapshots = snapshots;
    let direct_depth: f64 = snapshots.iter().map(|pool| pool.reserve_usd).sum();
    let route = match two_hop_exit(state, mint, decimals, spot, &pools.data, direct_depth).await {
        Some((snapshot, _)) => {
            let route = if snapshots.is_empty() {
                ExitRoute::TwoHop
            } else {
                ExitRoute::DirectAndTwoHop
            };
            snapshots.push(snapshot);
            route
        }
        None => ExitRoute::Direct,
    };
    if snapshots.is_empty() {
        return Err(ApiError::bad_request(
            "no_pool_depth",
            "no usable pool depth",
        ));
    }
    Ok((
        estimate(&ExitInput {
            spot_price_usd: spot,
            position_usd: paper,
            pools: snapshots,
            flags: RiskFlags::default(),
        }),
        route,
    ))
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
            exit_route: None,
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
            exit_route: None,
        };
    }
    match wallet_exit(
        state,
        &holding.mint,
        holding.decimals,
        spot.unwrap_or(0.0),
        paper,
    )
    .await
    {
        Ok((exit, route)) => WalletTokenResponse {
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
            exit_route: (route != ExitRoute::Direct).then_some(route),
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
            exit_route: None,
        },
    }
}

async fn wallet(
    Path(address): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_wallet(&address)?;
    if let Some(cached) = state.wallet_cache.get(&address).await
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&cached)
    {
        return Ok(Json(value));
    }
    let (mut holdings, source) = fetch_wallet_holdings(&state, &address).await?;
    let balance_body = state
        .http
        .post(&state.solana_rpc_url)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": "cashout-sol", "method": "getBalance", "params": [address] }))
        .send().await.map_err(|error| ApiError::internal(format!("Solana balance request failed: {}", error.without_url())))?
        .json::<serde_json::Value>().await.map_err(|error| ApiError::internal(format!("invalid Solana balance response: {}", error.without_url())))?;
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
    let mut actual_dust = 0_usize;
    let mut candidates: Vec<(WalletHolding, f64)> = Vec::new();
    for holding in holdings {
        let preliminary = if stable_or_sol(&holding.mint) {
            holding.amount
                * if holding.mint == SOL_MINT {
                    prices.get(SOL_MINT).copied().unwrap_or(0.0)
                } else {
                    1.0
                }
        } else {
            holding.amount * prices.get(&holding.mint).copied().unwrap_or(0.0)
        };
        let is_unpriced = !stable_or_sol(&holding.mint) && !prices.contains_key(&holding.mint);
        if preliminary < 1.0 && !is_unpriced {
            actual_dust += 1;
            continue;
        }
        candidates.push((holding, preliminary));
    }
    // Value the largest holdings first, at most WALLET_MAX_VALUED, eight at a time, each under a
    // per holding timeout and all inside one request budget. Anything not valued is listed.
    candidates.sort_by(|left, right| right.1.total_cmp(&left.1));
    let beyond_cap = candidates.split_off(candidates.len().min(WALLET_MAX_VALUED));
    let deadline = tokio::time::Instant::now() + WALLET_BUDGET;
    let results: Vec<(WalletHolding, Option<WalletTokenResponse>)> =
        futures_util::stream::iter(candidates)
            .map(|(holding, _)| {
                let state = state.clone();
                let prices = &prices;
                async move {
                    let limit = WALLET_HOLDING_TIMEOUT
                        .min(deadline.saturating_duration_since(tokio::time::Instant::now()));
                    let valued = tokio::time::timeout(
                        limit,
                        value_wallet_holding(&state, holding.clone(), prices),
                    )
                    .await
                    .ok();
                    (holding, valued)
                }
            })
            .buffer_unordered(WALLET_CONCURRENCY)
            .collect()
            .await;
    let mut tokens = Vec::new();
    let mut skipped: Vec<SkippedHolding> = Vec::new();
    for (holding, valued) in results {
        match valued {
            Some(token) => tokens.push(token),
            None => skipped.push(SkippedHolding {
                mint: holding.mint,
                symbol: holding.symbol,
                reason: "timed_out",
            }),
        }
    }
    skipped.extend(beyond_cap.into_iter().map(|(holding, _)| SkippedHolding {
        mint: holding.mint,
        symbol: holding.symbol,
        reason: "beyond_top_50",
    }));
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
    let trapped_positions = trapped(&tokens);
    tokens.sort_by(|left, right| right.paper_usd.total_cmp(&left.paper_usd));
    let truncated_count = tokens.len().saturating_sub(50);
    tokens.truncate(50);
    let value = serde_json::to_value(WalletResponse {
        address: address.clone(),
        paper_total_usd,
        take_home_total_usd,
        deductions,
        dust_count: actual_dust,
        unpriced_count,
        trapped_positions,
        tokens,
        total_positions,
        truncated_count,
        skipped,
        source,
    })
    .map_err(|error| ApiError::internal(error.to_string()))?;
    if let Ok(bytes) = serde_json::to_vec(&value) {
        state.wallet_cache.set(&address, &bytes).await;
    }
    Ok(Json(value))
}

const TRADES_LIMIT: usize = 20;

/// Latest trades from the token's deepest pool.
async fn latest_trades(
    coingecko: &CoinGeckoClient,
    mint: &str,
) -> Result<(String, Vec<market::TradeSummary>), ApiError> {
    let pools = coingecko
        .top_pools("solana", mint)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let deepest = pools
        .data
        .iter()
        .filter(|pool| is_exit_pool(mint, pool))
        .filter_map(|pool| {
            parse_number(pool.attributes.reserve_in_usd.as_deref())
                .map(|liquidity| (pool.attributes.address.clone(), liquidity))
        })
        .max_by(|left, right| left.1.total_cmp(&right.1))
        .map(|(address, _)| address)
        .ok_or_else(|| ApiError::bad_request("no_pool_depth", "CoinGecko returned no pools"))?;
    let response = coingecko
        .pool_trades("solana", &deepest)
        .await
        .map_err(|error| ApiError::internal(error.to_string()))?;
    let raw = response
        .data
        .iter()
        .map(|trade| {
            let attributes = &trade.attributes;
            market::RawTrade {
                tx_hash: &attributes.tx_hash,
                kind: &attributes.kind,
                block_timestamp: &attributes.block_timestamp,
                volume_in_usd: attributes.volume_in_usd.as_deref(),
                from_token_address: attributes.from_token_address.as_deref(),
                price_from_in_usd: attributes.price_from_in_usd.as_deref(),
                price_to_in_usd: attributes.price_to_in_usd.as_deref(),
                is_anomalous: attributes.is_anomalous.unwrap_or(false),
            }
        })
        .collect::<Vec<_>>();
    Ok((deepest, market::summarize_trades(mint, &raw, TRADES_LIMIT)))
}

async fn token_trades(
    Path(mint): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_mint(&mint)?;
    let (pool, trades) = latest_trades(&state.coingecko, &mint).await?;
    Ok(Json(serde_json::json!({
        "mint": mint,
        "pool_address": pool,
        "trades": trades,
        "source": "CoinGecko API",
    })))
}

#[derive(Deserialize)]
struct RpcOwnedAccountResponse {
    result: Option<RpcOwnedAccountResult>,
}
#[derive(Deserialize)]
struct RpcOwnedAccountResult {
    value: Option<RpcOwnedAccountValue>,
}
#[derive(Deserialize)]
struct RpcOwnedAccountValue {
    owner: String,
    data: (String, String),
}

/// Tells a token mint from a wallet so one search box can route either.
async fn resolve(
    Path(address): Path<String>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    validate_wallet(&address).map_err(|_| {
        ApiError::bad_request(
            "invalid_address",
            "address must be a 32 byte Solana public key",
        )
    })?;
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "cashout-resolve",
        "method": "getAccountInfo",
        "params": [address, {"encoding": "base64"}]
    });
    let response = state
        .http
        .post(&state.solana_rpc_url)
        .json(&body)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|_| ApiError::internal("Solana RPC is unavailable".to_owned()))?
        .json::<RpcOwnedAccountResponse>()
        .await
        .map_err(|_| ApiError::internal("Solana RPC returned an unexpected body".to_owned()))?;
    let account = response.result.and_then(|result| result.value);
    let kind = match &account {
        Some(value) => {
            let data = base64::engine::general_purpose::STANDARD
                .decode(&value.data.0)
                .unwrap_or_default();
            market::classify(Some(value.owner.as_str()), &data)
        }
        None => market::classify(None, &[]),
    };
    Ok(Json(
        serde_json::json!({ "address": address, "kind": kind }),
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
                if let Ok((pool, trades)) = latest_trades(&coingecko, &mint).await {
                    let trades_event = serde_json::json!({
                        "type": "trades",
                        "mint": mint,
                        "pool_address": pool,
                        "trades": trades,
                        "source": "CoinGecko API",
                    });
                    if socket.send(Message::Text(trades_event.to_string().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    }
}
/// `samples_detail` comes in pages, newest first: `limit` (default 200, at most 1,000) and
/// `before`, the `next_cursor` of the previous page.
#[derive(Deserialize)]
struct AccuracyQuery {
    limit: Option<i64>,
    before: Option<i64>,
}

const DETAIL_PAGE: i64 = 200;
const DETAIL_PAGE_MAX: i64 = 1_000;

async fn accuracy(
    Query(query): Query<AccuracyQuery>,
    State(state): State<AppState>,
) -> Result<Json<AccuracyResponse>, ApiError> {
    let internal = |error: sqlx::Error| ApiError::internal(error.to_string());
    let limit = query.limit.unwrap_or(DETAIL_PAGE).clamp(1, DETAIL_PAGE_MAX);
    let detail = sqlx::query_as::<_, AccuracySampleResponse>("SELECT a.id, a.mint, t.symbol, a.size_usd::double precision AS size_usd, a.predicted_exit_usd::double precision AS predicted_exit_usd, a.quoted_exit_usd::double precision AS quoted_exit_usd, a.error_bps, a.dex, a.quote_at::text AS quote_at FROM accuracy_samples a LEFT JOIN tokens t ON t.mint = a.mint WHERE a.accepted = TRUE AND ($1::bigint IS NULL OR a.id < $1) ORDER BY a.id DESC LIMIT $2")
        .bind(query.before)
        .bind(limit)
        .fetch_all(&state.db)
        .await
        .map_err(internal)?;
    let next_cursor = (detail.len() as i64 == limit)
        .then(|| detail.last().map(|sample| sample.id))
        .flatten();
    let worst_samples = sqlx::query_as::<_, AccuracySampleResponse>("SELECT a.id, a.mint, t.symbol, a.size_usd::double precision AS size_usd, a.predicted_exit_usd::double precision AS predicted_exit_usd, a.quoted_exit_usd::double precision AS quoted_exit_usd, a.error_bps, a.dex, a.quote_at::text AS quote_at FROM accuracy_samples a LEFT JOIN tokens t ON t.mint = a.mint WHERE a.accepted = TRUE ORDER BY a.error_bps DESC LIMIT 10")
        .fetch_all(&state.db)
        .await
        .map_err(internal)?;
    let latest_samples = sqlx::query_as::<_, AccuracySampleResponse>("SELECT a.id, a.mint, t.symbol, a.size_usd::double precision AS size_usd, a.predicted_exit_usd::double precision AS predicted_exit_usd, a.quoted_exit_usd::double precision AS quoted_exit_usd, a.error_bps, a.dex, a.quote_at::text AS quote_at FROM accuracy_samples a LEFT JOIN tokens t ON t.mint = a.mint WHERE a.accepted = TRUE ORDER BY a.id DESC LIMIT 20")
        .fetch_all(&state.db)
        .await
        .map_err(internal)?;
    let (period_start, period_end, token_count, day_count): (Option<String>, Option<String>, i64, i64) = sqlx::query_as(
        "SELECT min(quote_at)::text, max(quote_at)::text, count(DISTINCT mint), count(DISTINCT date_trunc('day', quote_at)) FROM accuracy_samples WHERE accepted = TRUE",
    )
    .fetch_one(&state.db)
    .await
    .map_err(internal)?;
    let rows = sqlx::query_as::<_, ErrorRow>("SELECT size_bucket, dex, error_bps, model_version FROM accuracy_samples WHERE accepted = TRUE").fetch_all(&state.db).await.map_err(|error| ApiError::internal(error.to_string()))?;
    let all: Vec<f64> = rows.iter().map(|row| row.error_bps as f64).collect();
    let live: Vec<f64> = rows
        .iter()
        .filter(|row| row.model_version == LIVE_MODEL)
        .map(|row| row.error_bps as f64)
        .collect();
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
    let rejection_reasons: BTreeMap<String, i64> = sqlx::query_as::<_, (String, i64)>(
        "SELECT coalesce(rejection_reason, 'unspecified'), count(*) FROM accuracy_samples WHERE accepted = FALSE GROUP BY 1",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?
    .into_iter()
    .collect();
    let rejected_samples: i64 = rejection_reasons.values().sum();
    let mut samples_detail = detail;
    samples_detail.reverse();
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
        last_run_at: period_end.clone(),
        period_start,
        period_end,
        samples_detail,
        next_cursor,
        token_count,
        day_count,
        worst_samples,
        latest_samples,
        rejected_samples,
        live_model: LiveModelScore {
            model: LIVE_MODEL,
            metric: metric(&live),
        },
        rejection_reasons,
    }))
}
/// Median and p90 error by venue, pool type and size bucket over every accepted sample.
#[derive(Deserialize)]
struct BreakdownQuery {
    /// Only samples made by this model version, for example `v2-exit-pairs`.
    model: Option<String>,
    /// Only samples quoted at or after this time, for example `2026-12-22T03:00:00Z`.
    since: Option<String>,
}

async fn accuracy_breakdown(
    Query(query): Query<BreakdownQuery>,
    State(state): State<AppState>,
) -> Result<Json<breakdown::Breakdown>, ApiError> {
    let since = match query.since.as_deref().filter(|value| !value.is_empty()) {
        Some(text) => Some(
            chrono::DateTime::parse_from_rfc3339(text)
                .map_err(|_| {
                    ApiError::bad_request("invalid_since", "since must be an RFC 3339 time")
                })?
                .to_rfc3339(),
        ),
        None => None,
    };
    let rows = sqlx::query_as::<_, breakdown::Row>(
        "SELECT size_bucket, dex, main_pool_dex, error_bps, ((predicted_exit_usd - quoted_exit_usd) / NULLIF(quoted_exit_usd, 0) * 10000)::double precision AS signed_error_bps, baseline_error_bps, size_usd::double precision AS size_usd FROM accuracy_samples WHERE accepted = TRUE AND quoted_exit_usd > 0 AND ($1::text IS NULL OR model_version = $1) AND ($2::text IS NULL OR quote_at >= $2::text::timestamptz)",
    )
    .bind(query.model.filter(|model| !model.is_empty()))
    .bind(since)
    .fetch_all(&state.db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    Ok(Json(breakdown::breakdown(&rows)))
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
#[derive(FromRow)]
struct RegistryRow {
    mint: String,
    symbol: Option<String>,
    name: Option<String>,
    signature: Option<String>,
    slot: Option<i64>,
    confirmed_at: Option<String>,
    last_status: Option<String>,
    last_error: Option<String>,
    last_attempt_at: Option<String>,
    confirmed_updates: i64,
}

/// Tracked tokens with their latest confirmed registry write and latest attempt.
const REGISTRY_CACHE: Duration = Duration::from_secs(15);

async fn registry(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let mut cache = state.registry_cache.lock().await;
    if let Some((at, value)) = cache.as_ref()
        && at.elapsed() < REGISTRY_CACHE
    {
        return Ok(Json(value.clone()));
    }
    let value = build_registry(&state).await?;
    *cache = Some((Instant::now(), value.clone()));
    Ok(Json(value))
}

async fn build_registry(state: &AppState) -> Result<serde_json::Value, ApiError> {
    let rows = sqlx::query_as::<_, RegistryRow>(
        "WITH tracked AS (SELECT mint, symbol, name FROM tokens), \
         confirmed AS (SELECT DISTINCT ON (mint) mint, signature, slot, updated_at FROM registry_updates WHERE status = 'confirmed' ORDER BY mint, updated_at DESC), \
         attempt AS (SELECT DISTINCT ON (mint) mint, status, error, updated_at FROM registry_updates ORDER BY mint, updated_at DESC), \
         counts AS (SELECT mint, count(*) FILTER (WHERE status = 'confirmed') AS confirmed_updates FROM registry_updates GROUP BY mint) \
         SELECT t.mint, t.symbol, t.name, c.signature, c.slot, c.updated_at::text AS confirmed_at, a.status AS last_status, a.error AS last_error, a.updated_at::text AS last_attempt_at, coalesce(n.confirmed_updates, 0) AS confirmed_updates \
         FROM tracked t LEFT JOIN confirmed c USING (mint) LEFT JOIN attempt a USING (mint) LEFT JOIN counts n USING (mint) \
         ORDER BY c.updated_at DESC NULLS LAST, t.mint LIMIT 200",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|error| ApiError::internal(error.to_string()))?;
    let mints: Vec<String> = rows.iter().map(|row| row.mint.clone()).collect();
    let (onchain, current_slot, onchain_error) =
        match onchain::read_depths(&state.http, &state.registry_rpc_url, &mints).await {
            Ok((depths, slot)) => (depths, slot, None),
            Err(error) => {
                tracing::warn!(detail = %error, "registry read failed");
                (
                    vec![None; mints.len()],
                    None,
                    Some("devnet registry read failed"),
                )
            }
        };
    let tokens = rows
        .into_iter()
        .zip(onchain)
        .map(|(row, depth)| {
            serde_json::json!({
                "mint": row.mint,
                "symbol": row.symbol,
                "name": row.name,
                "last_confirmed": row.signature.map(|signature| serde_json::json!({
                    "signature": signature,
                    "slot": row.slot,
                    "updated_at": row.confirmed_at,
                })),
                "last_attempt": row.last_status.map(|status| serde_json::json!({
                    "status": status,
                    "error": row.last_error,
                    "updated_at": row.last_attempt_at,
                })),
                "confirmed_updates": row.confirmed_updates,
                "depth_address": onchain::depth_address(&row.mint).map(|address| address.to_string()),
                "onchain": depth,
            })
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "program_id": onchain::PROGRAM_ID,
        "cluster": "devnet",
        "haircut_sizes_usd": [1_000, 5_000, 25_000, 100_000],
        "current_slot": current_slot,
        "read_at": chrono::Utc::now().to_rfc3339(),
        "onchain_error": onchain_error,
        "tokens": tokens,
        "keeper": keeper_status(&state.db).await,
        "keeper_last_7_days": keeper_attempts_last_7_days(&state.db).await,
    }))
}
async fn docs() -> Json<serde_json::Value> {
    Json(
        serde_json::json!({ "openapi": "3.1.0", "info": { "title": "Cashout API", "version": "0.1.0" }, "paths": { "/healthz": {}, "/v1/token/{mint}": {}, "/v1/token/{mint}/exit": {}, "/v1/token/{mint}/curve": {}, "/v1/token/{mint}/stream": {}, "/v1/wallet/{address}": {}, "/v1/accuracy": {}, "/v1/accuracy/breakdown": {}, "/v1/discovery": {}, "/v1/registry": {}, "/v1/token/{mint}/trades": {}, "/v1/resolve/{address}": {} } }),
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

/// `WEB_ORIGIN` as a list, for example "https://cashout.vercel.app,https://cashout.app".
fn parse_origins(value: Option<&str>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(|origin| origin.trim().trim_end_matches('/').to_owned())
        .filter(|origin| !origin.is_empty())
        .collect()
}

/// An exact WEB_ORIGIN match, or a localhost origin on any port for local development.
fn origin_allowed(origin: &str, web_origins: &[String]) -> bool {
    if web_origins.iter().any(|allowed| allowed == origin) {
        return true;
    }
    let host = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    let port_ok = host.split_once(':').is_none_or(|(_, port)| {
        !port.is_empty() && port.chars().all(|character| character.is_ascii_digit())
    });
    matches!(name, "localhost" | "127.0.0.1") && port_ok
}

/// Hosts such as Railway set PORT; locally the API keeps 8080.
fn listen_address(port: Option<&str>) -> SocketAddr {
    let port = port
        .and_then(|value| value.trim().parse::<u16>().ok())
        .unwrap_or(8080);
    SocketAddr::from(([0, 0, 0, 0], port))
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
    let solana_rpc_url = env::var("SOLANA_RPC_URL")
        .unwrap_or_else(|_| "https://api.mainnet-beta.solana.com".to_owned());
    let pool_loader = Arc::new(cashout_clmm::rpc::RpcLoader::new(
        reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default(),
        solana_rpc_url,
        pool_accounts::redis_accounts(env::var("REDIS_URL").ok().as_deref()).await,
        pool_accounts::ACCOUNT_TTL_SECONDS,
    ));
    let state = AppState {
        pool_loader,
        db,
        http: reqwest::Client::new(),
        helius_api_key: env::var("HELIUS_API_KEY")
            .ok()
            .filter(|value| !value.is_empty()),
        registry_rpc_url: env::var("REGISTRY_RPC_URL")
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "https://api.devnet.solana.com".to_owned()),
        registry_cache: Arc::new(tokio::sync::Mutex::new(None)),
        wallet_cache: Arc::new(
            wallet_cache::WalletCache::connect(env::var("REDIS_URL").ok().as_deref()).await,
        ),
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
    let web_origins = parse_origins(env::var("WEB_ORIGIN").ok().as_deref());
    let limiter = Arc::new(Mutex::new(HashMap::new()));
    let app = Router::new()
        .route("/health", get(healthz))
        .route("/healthz", get(healthz))
        .route("/docs", get(docs))
        .route("/v1/token/{mint}", get(token_summary))
        .route("/v1/token/{mint}/exit", get(token_exit))
        .route("/v1/token/{mint}/curve", get(token_curve))
        .route("/v1/token/{mint}/stream", get(token_stream))
        .route("/v1/token/{mint}/trades", get(token_trades))
        .route("/v1/resolve/{address}", get(resolve))
        .route("/v1/wallet/{address}", get(wallet))
        .route("/v1/accuracy", get(accuracy))
        .route("/v1/accuracy/breakdown", get(accuracy_breakdown))
        .route("/v1/discovery", get(discovery))
        .route("/v1/registry", get(registry))
        .with_state(state)
        .layer(axum::middleware::from_fn_with_state(limiter, request_guard))
        // Browsers may call the API from WEB_ORIGIN (comma separated) and from localhost.
        .layer(
            tower_http::cors::CorsLayer::new()
                .allow_origin(tower_http::cors::AllowOrigin::predicate(
                    move |origin, _| {
                        origin
                            .to_str()
                            .is_ok_and(|value| origin_allowed(value, &web_origins))
                    },
                ))
                .allow_methods([axum::http::Method::GET]),
        );
    let address = listen_address(env::var("PORT").ok().as_deref());
    info!(%address, "listening");
    let listener = tokio::net::TcpListener::bind(address).await?;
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

    fn keeper(seconds_since_last_cycle: i64, failed: i32, low_balance: bool) -> KeeperStatus {
        KeeperStatus {
            authority: "keeper".to_owned(),
            balance_lamports: 1_250_000_000,
            min_balance_lamports: 50_000_000,
            low_balance,
            last_cycle_at: "2026-12-17 00:00:00+00".to_owned(),
            tracked: 51,
            planned: 3,
            skipped_unchanged: 48,
            confirmed: 3 - failed,
            failed,
            transactions: 1,
            priority_fee_micro_lamports: 1_000,
            last_error: None,
            seconds_since_last_cycle,
        }
    }

    #[test]
    fn health_reports_keeper_cycle_failures_balance_and_staleness() {
        let fresh = health_body(Some(&keeper(120, 0, false)));
        assert_eq!(fresh["status"], "ok");
        assert_eq!(fresh["keeper"]["state"], "ok");
        assert_eq!(fresh["keeper"]["stale"], false);
        assert_eq!(fresh["keeper"]["last_cycle_at"], "2026-12-17 00:00:00+00");
        assert_eq!(fresh["keeper"]["seconds_since_last_cycle"], 120);
        assert_eq!(fresh["keeper"]["last_failed"], 0);
        assert_eq!(fresh["keeper"]["balance_sol"], 1.25);
        assert_eq!(fresh["warnings"].as_array().unwrap().len(), 0);

        let at_limit = health_body(Some(&keeper(KEEPER_STALE_AFTER_SECONDS, 0, false)));
        assert_eq!(at_limit["keeper"]["stale"], false);

        let stale = health_body(Some(&keeper(KEEPER_STALE_AFTER_SECONDS + 1, 0, false)));
        assert_eq!(stale["status"], "ok");
        assert_eq!(stale["keeper"]["state"], "stale");
        assert_eq!(stale["keeper"]["stale"], true);

        let failing = health_body(Some(&keeper(60, 2, false)));
        assert_eq!(failing["keeper"]["state"], "degraded");
        assert_eq!(failing["keeper"]["last_failed"], 2);
        assert_eq!(
            failing["warnings"][0],
            "last keeper cycle had 2 failed updates"
        );

        let broke = health_body(Some(&keeper(60, 0, true)));
        assert_eq!(broke["keeper"]["state"], "low_balance");

        let never = health_body(None);
        assert_eq!(never["status"], "ok");
        assert_eq!(never["keeper"]["state"], "never_ran");
        assert_eq!(never["keeper"]["stale"], true);
        assert!(never["keeper"]["last_cycle_at"].is_null());
    }
    #[test]
    fn cors_allows_web_origin_and_localhost_only() {
        let origins = parse_origins(Some(" https://cashout.vercel.app/ , https://cashout.app "));
        assert_eq!(
            origins,
            vec!["https://cashout.vercel.app", "https://cashout.app"]
        );
        assert!(origin_allowed("https://cashout.vercel.app", &origins));
        assert!(origin_allowed("https://cashout.app", &origins));
        assert!(origin_allowed("http://localhost:3000", &origins));
        assert!(origin_allowed("http://127.0.0.1:3100", &origins));
        assert!(origin_allowed("http://localhost", &origins));
        assert!(!origin_allowed("https://evil.example", &origins));
        assert!(!origin_allowed("http://localhost.evil.example", &origins));
        assert!(!origin_allowed(
            "https://cashout.vercel.app.evil.example",
            &origins
        ));
        assert!(!origin_allowed("http://localhost:abc", &origins));
        assert!(parse_origins(None).is_empty());
    }

    #[test]
    fn listens_on_port_from_the_environment() {
        assert_eq!(listen_address(Some("4321")).port(), 4321);
        assert_eq!(listen_address(None).port(), 8080);
        assert_eq!(listen_address(Some("not a port")).port(), 8080);
        assert!(listen_address(Some("9000")).ip().is_unspecified());
    }

    #[test]
    fn only_sol_and_dollar_pools_are_exits() {
        let body = r#"{"data":[
            {"id":"a","type":"pool","attributes":{"address":"main","name":"JIMMY / SOL","reserve_in_usd":"35769"},"relationships":{"base_token":{"data":{"id":"solana_JIMMY","type":"token"}},"quote_token":{"data":{"id":"solana_So11111111111111111111111111111111111111112","type":"token"}}}},
            {"id":"b","type":"pool","attributes":{"address":"curve","name":"APED / JIMMY","reserve_in_usd":"21427"},"relationships":{"base_token":{"data":{"id":"solana_APED","type":"token"}},"quote_token":{"data":{"id":"solana_JIMMY","type":"token"}}}},
            {"id":"c","type":"pool","attributes":{"address":"bare","name":"JIMMY / ?","reserve_in_usd":"10"}}
        ]}"#;
        let pools: cashout_coingecko::ApiListResponse<
            cashout_coingecko::Resource<cashout_coingecko::PoolAttributes>,
        > = serde_json::from_str(body).expect("pools decode");
        let kept: Vec<_> = pools
            .data
            .iter()
            .filter(|pool| is_exit_pool("JIMMY", pool))
            .map(|pool| pool.attributes.address.as_str())
            .collect();
        assert_eq!(kept, ["main", "bare"]);
    }
    #[test]
    fn keeper_attempts_are_counted_by_outcome() {
        let rows = vec![
            ("confirmed".to_owned(), 250),
            ("failed".to_owned(), 3),
            ("pending".to_owned(), 9),
        ];
        assert_eq!(
            attempt_counts(&rows),
            AttemptCounts {
                confirmed: 250,
                failed: 3
            }
        );
        assert_eq!(attempt_counts(&[]), AttemptCounts::default());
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
    fn parses_das_json_rpc_result_with_metadata_symbols() {
        // Shape of a live getAssetsByOwner response on 2026-12-08: items under result,
        // symbol under content.metadata rather than token_info.
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "x",
            "result": {
                "total": 2, "limit": 1000, "page": 1,
                "items": [
                    {"id": "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump", "interface": "FungibleToken", "content": {"metadata": {"name": "VINE", "symbol": "VINE"}}, "token_info": {"balance": 2500000, "decimals": 6, "token_program": "TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA"}},
                    {"id": "Nft1111111111111111111111111111111111111111", "interface": "V1_NFT", "token_info": {"balance": 1, "decimals": 0}}
                ]
            }
        });
        let assets = parse_das_assets(&body);
        assert_eq!(assets.len(), 1);
        assert_eq!(assets[0].amount, 2.5);
        assert_eq!(assets[0].symbol.as_deref(), Some("VINE"));
        assert_eq!(das_page_len(&body), 2);
    }

    fn wallet_token(symbol: &str, haircut: f64, status: &'static str) -> WalletTokenResponse {
        WalletTokenResponse {
            mint: symbol.to_owned(),
            symbol: Some(symbol.to_owned()),
            name: None,
            amount: 1.0,
            decimals: 6,
            paper_usd: haircut * 4.0,
            take_home_usd: haircut * 3.0,
            haircut_usd: haircut,
            stuck_usd: 0.0,
            fees_usd: 0.0,
            price_impact_usd: haircut,
            status,
            exit_route: None,
        }
    }

    #[test]
    fn trapped_lists_only_priced_positions_with_a_haircut() {
        let tokens = vec![
            wallet_token("A", 5.0, "priced"),
            wallet_token("B", 0.0, "priced"),
            wallet_token("C", 0.0, "unpriced"),
            wallet_token("D", 50.0, "priced"),
            wallet_token("E", 1.0, "priced"),
            wallet_token("F", 0.5, "priced"),
        ];
        let symbols = trapped(&tokens)
            .into_iter()
            .filter_map(|token| token.symbol)
            .collect::<Vec<_>>();
        assert_eq!(symbols, vec!["D", "A", "E"]);
    }

    #[tokio::test]
    async fn server_errors_hide_upstream_detail() {
        let response =
            ApiError::internal("request to https://mainnet.helius-rpc.com/?api-key=SECRET failed")
                .into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("SECRET") && !text.contains("helius"));
        let client = ApiError::bad_request("invalid_mint", "mint must be base58").into_response();
        let body = axum::body::to_bytes(client.into_body(), 4096)
            .await
            .expect("body");
        assert!(String::from_utf8_lossy(&body).contains("mint must be base58"));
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
