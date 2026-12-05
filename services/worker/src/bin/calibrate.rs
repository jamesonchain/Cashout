use cashout_engine::{ExitInput, PoolSnapshot, RiskFlags, estimate};
use cashout_worker::{AccuracySample, JupiterClient, QuoteResponse, summarize};
use reqwest::Client;
use serde::Deserialize;
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::collections::{HashMap, HashSet};
use std::env;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CG_BASE: &str = "https://pro-api.coingecko.com/api/v3";
// Jupiter currently returns TOKEN_NOT_TRADABLE for the documented USDC mint in this environment.
// USDT is the live dollar stablecoin route used for this calibration pass.
const OUTPUT_STABLE_MINT: &str = "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB";
const NETWORK: &str = "solana";

#[derive(Debug, Deserialize)]
struct CoinList {
    id: String,
    platforms: HashMap<String, String>,
}
#[derive(Debug, Deserialize)]
struct MegaCoin {
    id: String,
}
#[derive(Debug, Deserialize)]
struct TokenEnvelope {
    data: TokenResource,
}
#[derive(Debug, Deserialize)]
struct TokenResource {
    attributes: TokenAttrs,
}
#[derive(Debug, Deserialize)]
struct TokenAttrs {
    decimals: u8,
    price_usd: Option<String>,
}
#[derive(Debug, Deserialize)]
struct PoolEnvelope {
    data: Vec<PoolResource>,
}
#[derive(Debug, Deserialize)]
struct PoolResource {
    attributes: PoolAttrs,
}
#[derive(Debug, Deserialize)]
struct PoolAttrs {
    reserve_in_usd: Option<String>,
    volume_usd: Option<VolumeUsd>,
}
#[derive(Debug, Deserialize)]
struct VolumeUsd {
    h24: Option<String>,
}

#[derive(Debug)]
struct Attempt {
    mint: String,
    symbol: String,
    size_usd: f64,
    predicted: f64,
    quoted: f64,
    error_bps: f64,
    dex: String,
    accepted: bool,
    reason: Option<String>,
    age: f64,
}

fn required(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| format!("missing {name}"))
}
fn size_bucket(size: f64) -> &'static str {
    match size as u64 {
        100 => "$100",
        1_000 => "$1,000",
        _ => "$10,000",
    }
}
fn now_secs() -> Result<i64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .map_err(|error| error.to_string())
}

async fn cg_get<T: serde::de::DeserializeOwned>(
    client: &Client,
    key: &str,
    path: &str,
    query: &[(&str, String)],
) -> Result<T, String> {
    client
        .get(format!("{CG_BASE}{path}"))
        .header("x-cg-pro-api-key", key)
        .query(query)
        .send()
        .await
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())
}

fn pool_snapshots(pools: &[PoolResource]) -> Vec<PoolSnapshot> {
    pools
        .iter()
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
        .collect()
}
fn dex_name(quote: &QuoteResponse) -> String {
    quote
        .route_plan
        .first()
        .and_then(|route| route.swap_info.label.clone())
        .unwrap_or_else(|| "unknown".to_owned())
}

async fn persist(
    pool: &PgPool,
    attempt: &Attempt,
    snapshot_at: i64,
    quote_at: i64,
) -> Result<(), String> {
    sqlx::query("INSERT INTO accuracy_samples (mint,size_usd,predicted_exit_usd,quoted_exit_usd,error_bps,snapshot_at,quote_at,size_bucket,dex,snapshot_age_seconds,accepted,rejection_reason) VALUES ($1,$2,$3,$4,$5,to_timestamp($6),to_timestamp($7),$8,$9,$10,$11,$12)").bind(&attempt.mint).bind(attempt.size_usd).bind(attempt.predicted).bind(attempt.quoted).bind(attempt.error_bps.round() as i32).bind(snapshot_at).bind(quote_at).bind(size_bucket(attempt.size_usd)).bind(&attempt.dex).bind(attempt.age).bind(attempt.accepted).bind(&attempt.reason).execute(pool).await.map(|_| ()).map_err(|error| error.to_string())
}

#[tokio::main]
async fn main() -> Result<(), String> {
    dotenvy::dotenv().ok();
    let cg_key = required("COINGECKO_API_KEY")?;
    let jup_key = required("JUPITER_API_KEY")?;
    let db_url = required("DATABASE_URL")?;
    let db = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .map_err(|error| format!("database: {error}"))?;
    sqlx::migrate!("../../migrations")
        .run(&db)
        .await
        .map_err(|error| format!("migration: {error}"))?;
    let http = Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|error| error.to_string())?;
    let mut megafilter_order = Vec::new();
    let mut megafilter_ids = HashSet::new();
    for category in ["pump-fun", "solana-ecosystem"] {
        for order in ["volume_desc", "volume_asc"] {
            for page in 1..=25 {
                let megafilter: Vec<MegaCoin> = cg_get(
                    &http,
                    &cg_key,
                    "/coins/megafilter",
                    &[
                        ("vs_currency", "usd".to_owned()),
                        ("order", order.to_owned()),
                        ("category", category.to_owned()),
                        ("page", page.to_string()),
                    ],
                )
                .await?;
                if megafilter.is_empty() {
                    break;
                }
                for coin in megafilter {
                    if megafilter_ids.insert(coin.id.clone()) {
                        megafilter_order.push(coin.id);
                    }
                }
            }
        }
    }
    let coin_list: Vec<CoinList> = cg_get(
        &http,
        &cg_key,
        "/coins/list",
        &[
            ("include_platform", "true".to_owned()),
            ("status", "active".to_owned()),
        ],
    )
    .await?;
    let platform_by_id: HashMap<String, String> = coin_list
        .into_iter()
        .filter_map(|coin| {
            coin.platforms
                .get(NETWORK)
                .cloned()
                .map(|mint| (coin.id, mint))
        })
        .collect();
    let candidates: Vec<(String, String)> = megafilter_order
        .into_iter()
        .filter_map(|id| platform_by_id.get(&id).cloned().map(|mint| (id, mint)))
        .collect();
    eprintln!(
        "megafilter_ids={} solana_candidates={}",
        megafilter_ids.len(),
        candidates.len()
    );
    let jupiter = JupiterClient::new(jup_key);
    let mut attempts = Vec::new();
    let mut buckets: HashMap<&str, usize> = HashMap::new();
    for (coin_id, mint) in candidates.into_iter().take(300) {
        if buckets.values().sum::<usize>() >= 50 {
            break;
        }
        if coin_id.contains("usd") || coin_id.contains("stable") || coin_id == "tether" {
            continue;
        }
        let snapshot_started = Instant::now();
        let token: TokenEnvelope = match cg_get(
            &http,
            &cg_key,
            &format!("/onchain/networks/{NETWORK}/tokens/{mint}"),
            &[],
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                eprintln!("skip token {}: {}", mint, error);
                continue;
            }
        };
        let price = match token
            .data
            .attributes
            .price_usd
            .as_deref()
            .and_then(|value| value.parse::<f64>().ok())
        {
            Some(value) if value > 0.0 => value,
            _ => {
                eprintln!("skip token {}: no positive CoinGecko price", coin_id);
                continue;
            }
        };
        let pools: PoolEnvelope = match cg_get(
            &http,
            &cg_key,
            &format!("/onchain/networks/{NETWORK}/tokens/{mint}/pools"),
            &[],
        )
        .await
        {
            Ok(value) => value,
            Err(error) => {
                eprintln!("skip pools {}: {}", mint, error);
                continue;
            }
        };
        let snapshots = pool_snapshots(&pools.data);
        if snapshots.is_empty() {
            eprintln!("skip token {}: no usable pools", coin_id);
            continue;
        }
        let liquidity = snapshots.iter().map(|pool| pool.reserve_usd).sum::<f64>();
        let bucket = if liquidity < 25_000.0 {
            "thin"
        } else if liquidity < 250_000.0 {
            "mid"
        } else {
            "deep"
        };
        if *buckets.get(bucket).unwrap_or(&0) >= 17 {
            continue;
        }
        let snapshot_at = now_secs()?;
        for size in [100.0, 1_000.0, 10_000.0] {
            let raw =
                (size / price * 10_f64.powi(token.data.attributes.decimals as i32)).floor() as u64;
            if raw == 0 {
                continue;
            }
            let prediction = estimate(&ExitInput {
                spot_price_usd: price,
                position_usd: size,
                pools: snapshots.clone(),
                flags: RiskFlags::default(),
            })
            .exit_usd;
            let quote = match jupiter.quote(&mint, OUTPUT_STABLE_MINT, raw).await {
                Ok(value) => value,
                Err(_) => {
                    continue;
                }
            };
            let quoted = match quote
                .out_amount
                .parse::<f64>()
                .ok()
                .map(|value| value / 1_000_000.0)
            {
                Some(value) => value,
                None => continue,
            };
            let age = snapshot_started.elapsed().as_secs_f64();
            let accepted = age <= 15.0;
            let attempt = Attempt {
                mint: mint.clone(),
                symbol: coin_id.clone(),
                size_usd: size,
                predicted: prediction,
                quoted,
                error_bps: if accepted {
                    (prediction - quoted).abs() / quoted.max(0.0000001) * 10_000.0
                } else {
                    0.0
                },
                dex: dex_name(&quote),
                accepted,
                reason: (!accepted).then(|| "snapshot_quote_gap_above_15_seconds".to_owned()),
                age,
            };
            persist(&db, &attempt, snapshot_at, now_secs()?).await?;
            println!(
                "| {} | {} | ${:.2} | ${:.2} | {:.0} bps | {:.2}s | {} |",
                attempt.symbol,
                attempt.mint,
                attempt.predicted,
                attempt.quoted,
                attempt.error_bps,
                attempt.age,
                if attempt.accepted {
                    "accepted"
                } else {
                    "rejected"
                }
            );
            attempts.push(attempt);
        }
        *buckets.entry(bucket).or_insert(0) += 1;
    }
    let accepted: Vec<AccuracySample> = attempts
        .iter()
        .filter(|attempt| attempt.accepted)
        .map(|attempt| AccuracySample {
            size_usd: attempt.size_usd,
            predicted_exit_usd: attempt.predicted,
            quoted_exit_usd: attempt.quoted,
            snapshot_age_seconds: attempt.age,
            dex: attempt.dex.clone(),
        })
        .collect();
    let summary = summarize(&accepted);
    eprintln!(
        "accepted={} median_abs_error_bps={:.1} p90_abs_error_bps={:.1}",
        summary.count, summary.median_abs_error_bps, summary.p90_abs_error_bps
    );
    if accepted.len() < 50 {
        return Err(format!(
            "only {} accepted samples; refusing to claim a 50-token pass",
            accepted.len()
        ));
    }
    Ok(())
}
