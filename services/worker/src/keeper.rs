//! Registry keeper: every cycle it refreshes pool snapshots, computes depth for the top tracked
//! tokens, skips tokens that have not moved, and writes the rest to the devnet registry in
//! packed transactions. Every attempt is recorded in `registry_updates`.

use cashout_engine::{ExitInput, PoolSnapshot, estimate};
use cashout_worker::ingest;
use cashout_worker::registry::{
    self, DepthValues, PlannedUpdate, RegistryRpc, RetryPolicy, SendError, Thresholds,
};
use solana_client::{client_error::ClientError, rpc_client::RpcClient};
use solana_sdk::{
    commitment_config::CommitmentConfig,
    hash::Hash,
    pubkey::Pubkey,
    signature::{Keypair, Signature, Signer, read_keypair_file},
    transaction::{Transaction, TransactionError},
};
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{collections::BTreeMap, env, str::FromStr, sync::Arc, time::Duration};

const PROGRAM_ID: &str = "4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ";
const SIZES: [f64; 4] = [1_000.0, 5_000.0, 25_000.0, 100_000.0];
const MAX_MINTS_PER_CYCLE: usize = 100;
// Upper bounds per phase. A stalled network read is logged and the cycle moves on.
const INGEST_TIMEOUT: Duration = Duration::from_secs(300);
const DB_TIMEOUT: Duration = Duration::from_secs(30);
/// Rent for one TokenDepth account (92 bytes) on Solana, rounded up, plus a fee margin.
const LAMPORTS_PER_NEW_ACCOUNT: u64 = 1_600_000;
const LAMPORTS_PER_TRANSACTION: u64 = 50_000;
const DEFAULT_MIN_BALANCE_LAMPORTS: u64 = 50_000_000;

type RegistryUpdate = PlannedUpdate;

/// The real devnet RPC behind the keeper core's trait.
struct DevnetRpc {
    client: RpcClient,
}

fn classify(error: &ClientError) -> SendError {
    // Error text from the client can include the RPC URL; keep only the kind.
    match error.get_transaction_error() {
        Some(TransactionError::BlockhashNotFound) | None => {
            SendError::Transient(format!("{:?}", error.kind).chars().take(240).collect())
        }
        // A program error is final: record it by name, for example OlderTimestamp (6010).
        Some(other) => SendError::Rejected(cashout_worker::registry::name_program_error(
            &other.to_string(),
        )),
    }
}

fn short(error: &ClientError) -> String {
    format!("{:?}", error.kind).chars().take(240).collect()
}

impl RegistryRpc for DevnetRpc {
    fn latest_blockhash(&self) -> Result<Hash, String> {
        self.client
            .get_latest_blockhash()
            .map_err(|error| short(&error))
    }
    fn slot(&self) -> Result<u64, String> {
        self.client.get_slot().map_err(|error| short(&error))
    }
    fn balance(&self, address: &Pubkey) -> Result<u64, String> {
        self.client
            .get_balance(address)
            .map_err(|error| short(&error))
    }
    fn accounts(&self, keys: &[Pubkey]) -> Result<Vec<Option<Vec<u8>>>, String> {
        self.client
            .get_multiple_accounts(keys)
            .map(|accounts| {
                accounts
                    .into_iter()
                    .map(|account| account.map(|value| value.data))
                    .collect()
            })
            .map_err(|error| short(&error))
    }
    fn recent_priority_fees(&self, writable: &[Pubkey]) -> Result<Vec<u64>, String> {
        self.client
            .get_recent_prioritization_fees(writable)
            .map(|fees| fees.into_iter().map(|fee| fee.prioritization_fee).collect())
            .map_err(|error| short(&error))
    }
    fn send_and_confirm(&self, transaction: &Transaction) -> Result<(Signature, u64), SendError> {
        let signature = self
            .client
            .send_and_confirm_transaction(transaction)
            .map_err(|error| classify(&error))?;
        let slot = self
            .client
            .get_signature_statuses(&[signature])
            .ok()
            .and_then(|response| response.value.into_iter().next().flatten())
            .map_or(0, |status| status.slot);
        Ok((signature, slot))
    }
}

#[derive(Debug, Default)]
struct CycleReport {
    balance_lamports: u64,
    min_balance_lamports: u64,
    low_balance: bool,
    tracked: usize,
    planned: usize,
    skipped_unchanged: usize,
    confirmed: usize,
    failed: usize,
    transactions: usize,
    priority_fee: u64,
    last_error: Option<String>,
}

pub async fn run(
    heartbeat: Arc<cashout_worker::health::Heartbeat>,
) -> Result<(), Box<dyn std::error::Error>> {
    let database_url = env::var("DATABASE_URL")?;
    // Registry writes go to devnet only. SOLANA_RPC_URL is mainnet and is never used for writes.
    let rpc_url = env::var("REGISTRY_RPC_URL")
        .map_err(|_| "REGISTRY_RPC_URL must be set to a devnet RPC for registry writes")?;
    let payer = Arc::new(load_keypair()?);
    let db = PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(DB_TIMEOUT)
        // Serverless Postgres drops idle sockets; recycle connections before that happens.
        .idle_timeout(Duration::from_secs(120))
        .max_lifetime(Duration::from_secs(900))
        .connect(&database_url)
        .await
        .map_err(|_| "database connection failed")?;
    let rpc = Arc::new(DevnetRpc {
        client: RpcClient::new_with_timeout_and_commitment(
            rpc_url,
            Duration::from_secs(30),
            CommitmentConfig::confirmed(),
        ),
    });
    let program_id = Pubkey::from_str(PROGRAM_ID)?;
    let config = registry::config_address(&program_id);
    if rpc
        .accounts(&[config])
        .ok()
        .and_then(|accounts| accounts.into_iter().next().flatten())
        .is_none()
    {
        return Err("registry config is not initialized on devnet; run scripts/initialize_depth_registry.ts".into());
    }
    let interval = env_u64("KEEPER_INTERVAL_SECONDS").unwrap_or(300);
    let max_cycles = env_u64("KEEPER_MAX_CYCLES");
    let min_balance =
        env_u64("KEEPER_MIN_BALANCE_LAMPORTS").unwrap_or(DEFAULT_MIN_BALANCE_LAMPORTS);
    let ingest_client = match ingest::client_from_env().await {
        Ok(client) => Some(client),
        Err(error) => {
            eprintln!("keeper: pool ingest disabled: {error}");
            None
        }
    };
    let max_tokens = ingest::max_tokens_from_env();
    let mut cycle = 0_u64;
    loop {
        cycle += 1;
        if let Some(client) = &ingest_client {
            match tokio::time::timeout(INGEST_TIMEOUT, ingest::run_once(&db, client, max_tokens))
                .await
            {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => eprintln!("keeper: ingest failed: {error}"),
                Err(_) => eprintln!("keeper: ingest timed out"),
            }
        }
        let report = run_cycle(&db, rpc.clone(), payer.clone(), program_id, min_balance).await;
        println!(
            "keeper: cycle={cycle} tracked={} planned={} skipped_unchanged={} transactions={} confirmed={} failed={} balance_sol={:.4} low_balance={} priority_fee={}{}",
            report.tracked,
            report.planned,
            report.skipped_unchanged,
            report.transactions,
            report.confirmed,
            report.failed,
            report.balance_lamports as f64 / 1e9,
            report.low_balance,
            report.priority_fee,
            report
                .last_error
                .as_deref()
                .map(|error| format!(" error={error}"))
                .unwrap_or_default()
        );
        heartbeat.beat(chrono::Utc::now().timestamp());
        if let Err(error) = record_status(&db, &payer.pubkey(), &report).await {
            eprintln!("keeper: could not record status: {error}");
        }
        if max_cycles.is_some_and(|limit| cycle >= limit) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;
    }
}

/// The keeper keypair from `KEEPER_KEYPAIR_JSON` (a secret holding the JSON byte array, for
/// hosts like Fly.io) or from the file at `KEEPER_KEYPAIR_PATH`. Errors never include key bytes.
fn load_keypair() -> Result<Keypair, Box<dyn std::error::Error>> {
    if let Ok(json) = env::var("KEEPER_KEYPAIR_JSON")
        && !json.trim().is_empty()
    {
        return parse_keypair_json(&json)
            .ok_or_else(|| "KEEPER_KEYPAIR_JSON is not a 64 byte keypair array".into());
    }
    let path = env::var("KEEPER_KEYPAIR_PATH")
        .map_err(|_| "set KEEPER_KEYPAIR_JSON or KEEPER_KEYPAIR_PATH")?;
    read_keypair_file(&path).map_err(|_| "keeper keypair could not be read".into())
}

fn parse_keypair_json(json: &str) -> Option<Keypair> {
    let bytes: Vec<u8> = serde_json::from_str(json.trim()).ok()?;
    if bytes.len() != 64 {
        return None;
    }
    Keypair::try_from(bytes.as_slice()).ok()
}

fn env_u64(name: &str) -> Option<u64> {
    env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
}

async fn run_cycle(
    db: &PgPool,
    rpc: Arc<DevnetRpc>,
    payer: Arc<Keypair>,
    program_id: Pubkey,
    min_balance: u64,
) -> CycleReport {
    let mut report = CycleReport {
        min_balance_lamports: min_balance,
        ..CycleReport::default()
    };
    let updates = match tokio::time::timeout(DB_TIMEOUT, collect_updates(db)).await {
        Ok(Ok(updates)) => updates,
        Ok(Err(error)) => {
            report.last_error = Some(format!("reading snapshots failed: {error}"));
            return report;
        }
        Err(_) => {
            report.last_error = Some("reading snapshots timed out".to_owned());
            return report;
        }
    };
    report.tracked = updates.len();
    let blocking_rpc = rpc.clone();
    let blocking_payer = payer.clone();
    // The Solana client is blocking; keep it off the async workers.
    let joined = tokio::task::spawn_blocking(move || {
        plan_and_send(
            blocking_rpc.as_ref(),
            blocking_payer.as_ref(),
            program_id,
            &updates,
            min_balance,
        )
    })
    .await;
    let (plan, outcomes) = match joined {
        Ok(result) => result,
        Err(_) => {
            report.last_error = Some("keeper task panicked".to_owned());
            return report;
        }
    };
    report.balance_lamports = plan.balance_lamports;
    report.low_balance = plan.low_balance;
    report.planned = plan.planned;
    report.skipped_unchanged = plan.skipped;
    report.transactions = plan.batch_sizes.len();
    report.priority_fee = plan.priority_fee;
    report.last_error = plan.error;
    let sizes: BTreeMap<String, usize> = plan
        .batch_sizes
        .iter()
        .flat_map(|(mints, size)| mints.iter().map(move |mint| (mint.to_string(), *size)))
        .collect();
    for outcome in outcomes {
        let mint = outcome.mint.to_string();
        let batch_size = sizes.get(&mint).copied().unwrap_or(1) as i32;
        let query = match &outcome.result {
            Ok((signature, slot)) => {
                report.confirmed += 1;
                sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error, batch_size) VALUES ($1, $2, $3, now(), 'confirmed', NULL, $4)")
                    .bind(mint.clone())
                    .bind(signature.clone())
                    .bind(i64::try_from(*slot).unwrap_or(i64::MAX))
                    .bind(batch_size)
            }
            Err(error) => {
                report.failed += 1;
                sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error, batch_size) VALUES ($1, '', 0, now(), 'failed', $2, $3)")
                    .bind(mint.clone())
                    .bind(error.clone())
                    .bind(batch_size)
            }
        };
        match tokio::time::timeout(DB_TIMEOUT, query.execute(db)).await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => eprintln!("keeper: recording {mint} failed: {error}"),
            Err(_) => eprintln!("keeper: recording {mint} timed out"),
        }
    }
    report
}

#[derive(Debug, Default)]
struct Plan {
    balance_lamports: u64,
    low_balance: bool,
    planned: usize,
    skipped: usize,
    priority_fee: u64,
    batch_sizes: Vec<(Vec<Pubkey>, usize)>,
    error: Option<String>,
}

/// Decides what to write, checks the balance can pay for it, then packs and sends.
fn plan_and_send<R: RegistryRpc>(
    rpc: &R,
    payer: &Keypair,
    program_id: Pubkey,
    updates: &[RegistryUpdate],
    min_balance: u64,
) -> (Plan, Vec<registry::Outcome>) {
    let mut plan = Plan::default();
    let mints: Vec<Pubkey> = updates.iter().map(|update| update.mint).collect();
    let existing = match registry::read_existing(rpc, &program_id, &mints) {
        Ok(existing) => existing,
        Err(error) => {
            plan.error = Some(format!("reading registry accounts failed: {error}"));
            return (plan, Vec::new());
        }
    };
    let now = chrono::Utc::now().timestamp();
    let thresholds = Thresholds::default();
    let mut due = Vec::new();
    let mut new_accounts = 0_u64;
    for (update, current) in updates.iter().zip(existing.iter()) {
        if registry::needs_update(&update.values, current.as_ref(), now, &thresholds) {
            new_accounts += u64::from(current.is_none());
            due.push(*update);
        } else {
            plan.skipped += 1;
        }
    }
    plan.planned = due.len();
    plan.balance_lamports = rpc.balance(&payer.pubkey()).unwrap_or(0);
    if due.is_empty() {
        plan.low_balance = plan.balance_lamports < min_balance;
        return (plan, Vec::new());
    }
    let batches = registry::pack(program_id, payer, &due);
    let needed =
        new_accounts * LAMPORTS_PER_NEW_ACCOUNT + batches.len() as u64 * LAMPORTS_PER_TRANSACTION;
    if plan.balance_lamports < min_balance.saturating_add(needed) {
        plan.low_balance = true;
        plan.error = Some(format!(
            "keeper balance {:.4} SOL is below the {:.4} SOL floor plus {:.4} SOL needed for this cycle; no updates sent",
            plan.balance_lamports as f64 / 1e9,
            min_balance as f64 / 1e9,
            needed as f64 / 1e9
        ));
        return (plan, Vec::new());
    }
    let writable: Vec<Pubkey> = due
        .iter()
        .take(128)
        .map(|update| registry::depth_address(&program_id, &update.mint))
        .collect();
    plan.priority_fee =
        registry::choose_priority_fee(&rpc.recent_priority_fees(&writable).unwrap_or_default());
    plan.batch_sizes = batches
        .iter()
        .map(|batch| {
            (
                batch.iter().map(|update| update.mint).collect(),
                batch.len(),
            )
        })
        .collect();
    let outcomes = registry::submit(
        rpc,
        &registry::SendContext {
            payer,
            program_id,
            unix: now,
            priority_fee: plan.priority_fee,
            policy: RetryPolicy::default(),
            sleep: &std::thread::sleep,
        },
        &batches,
    );
    (plan, outcomes)
}

async fn record_status(
    db: &PgPool,
    authority: &Pubkey,
    report: &CycleReport,
) -> Result<(), sqlx::Error> {
    let to_i32 = |value: usize| i32::try_from(value).unwrap_or(i32::MAX);
    sqlx::query("INSERT INTO keeper_status (id, authority, balance_lamports, min_balance_lamports, low_balance, last_cycle_at, tracked, planned, skipped_unchanged, confirmed, failed, transactions, priority_fee_micro_lamports, last_error) VALUES (1, $1, $2, $3, $4, now(), $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT (id) DO UPDATE SET authority = EXCLUDED.authority, balance_lamports = EXCLUDED.balance_lamports, min_balance_lamports = EXCLUDED.min_balance_lamports, low_balance = EXCLUDED.low_balance, last_cycle_at = EXCLUDED.last_cycle_at, tracked = EXCLUDED.tracked, planned = EXCLUDED.planned, skipped_unchanged = EXCLUDED.skipped_unchanged, confirmed = EXCLUDED.confirmed, failed = EXCLUDED.failed, transactions = EXCLUDED.transactions, priority_fee_micro_lamports = EXCLUDED.priority_fee_micro_lamports, last_error = EXCLUDED.last_error")
        .bind(authority.to_string())
        .bind(i64::try_from(report.balance_lamports).unwrap_or(i64::MAX))
        .bind(i64::try_from(report.min_balance_lamports).unwrap_or(i64::MAX))
        .bind(report.low_balance)
        .bind(to_i32(report.tracked))
        .bind(to_i32(report.planned))
        .bind(to_i32(report.skipped_unchanged))
        .bind(to_i32(report.confirmed))
        .bind(to_i32(report.failed))
        .bind(to_i32(report.transactions))
        .bind(i64::try_from(report.priority_fee).unwrap_or(i64::MAX))
        .bind(report.last_error.clone())
        .execute(db)
        .await
        .map(|_| ())
}

/// One row of the latest snapshot batch for a mint.
struct SnapshotRow {
    mint: String,
    price_usd: Option<f64>,
    reserve_usd: f64,
    volume_24h_usd: f64,
}

async fn collect_updates(
    db: &PgPool,
) -> Result<Vec<RegistryUpdate>, Box<dyn std::error::Error + Send + Sync>> {
    // Every pool from each mint's most recent ingest batch, not one arbitrary pool.
    let rows = sqlx::query("SELECT p.mint, p.price_usd::text AS price_usd, p.reserve_usd::text AS reserve_usd, p.volume_24h_usd::text AS volume_24h_usd FROM pool_snapshots p JOIN (SELECT mint, max(captured_at) AS at FROM pool_snapshots GROUP BY mint) latest ON latest.mint = p.mint AND latest.at = p.captured_at ORDER BY p.mint")
        .fetch_all(db)
        .await?;
    let parse = |row: &sqlx::postgres::PgRow, column: &str| {
        row.try_get::<Option<String>, _>(column)
            .ok()
            .flatten()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    let rows = rows
        .iter()
        .filter_map(|row| {
            Some(SnapshotRow {
                mint: row.try_get::<String, _>("mint").ok()?,
                price_usd: parse(row, "price_usd"),
                reserve_usd: parse(row, "reserve_usd").unwrap_or(0.0),
                volume_24h_usd: parse(row, "volume_24h_usd").unwrap_or(0.0),
            })
        })
        .collect::<Vec<_>>();
    Ok(build_updates(&rows))
}

/// Registry values for the deepest `MAX_MINTS_PER_CYCLE` tokens, deepest first.
fn build_updates(rows: &[SnapshotRow]) -> Vec<RegistryUpdate> {
    let mut by_mint: BTreeMap<&str, (Option<f64>, Vec<PoolSnapshot>)> = BTreeMap::new();
    for row in rows {
        let entry = by_mint.entry(row.mint.as_str()).or_default();
        if entry.0.is_none() {
            entry.0 = row.price_usd.filter(|price| *price > 0.0);
        }
        if row.reserve_usd > 0.0 {
            entry.1.push(PoolSnapshot {
                reserve_usd: row.reserve_usd,
                fee_bps: 30.0,
                effective_depth_factor: 1.0,
                volume_24h_usd: row.volume_24h_usd,
                exit_curve: None,
            });
        }
    }
    let mut ranked: Vec<(f64, RegistryUpdate)> = by_mint
        .into_iter()
        .filter_map(|(mint, (spot, pools))| {
            let mint = Pubkey::from_str(mint).ok()?;
            let spot = spot?;
            // The program stores price in whole micro USD and rejects zero. A price that
            // rounds to zero is skipped rather than written as a made up minimum.
            let spot_price_micro_usd = (spot * 1_000_000.0).round();
            if pools.is_empty() || spot_price_micro_usd < 1.0 {
                return None;
            }
            let depth = pools.iter().map(|pool| pool.reserve_usd).sum::<f64>();
            let haircut_bps = SIZES.map(|size| {
                let result = estimate(&ExitInput {
                    spot_price_usd: spot,
                    position_usd: size,
                    pools: pools.clone(),
                    flags: Default::default(),
                });
                (result.haircut_pct * 100.0).round().clamp(0.0, 10_000.0) as u16
            });
            // Clean exit and confidence come from the engine at the largest registry size.
            let largest = estimate(&ExitInput {
                spot_price_usd: spot,
                position_usd: 100_000.0,
                pools: pools.clone(),
                flags: Default::default(),
            });
            let clean = largest.max_clean_exit_usd;
            Some((
                depth,
                PlannedUpdate {
                    mint,
                    values: DepthValues {
                        spot_price_micro_usd: spot_price_micro_usd as u64,
                        haircut_bps,
                        max_clean_exit_usd: clean.round().max(0.0) as u64,
                        confidence: largest.confidence,
                        flags: 0,
                    },
                },
            ))
        })
        .collect();
    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));
    ranked
        .into_iter()
        .take(MAX_MINTS_PER_CYCLE)
        .map(|(_, update)| update)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINT_A: &str = "6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump";
    const MINT_B: &str = "2qEHjDLDLbuBgRYvsxhc5D6uDWAivNFZGan56P1tpump";

    fn row(mint: &str, price: Option<f64>, reserve: f64) -> SnapshotRow {
        SnapshotRow {
            mint: mint.to_owned(),
            price_usd: price,
            reserve_usd: reserve,
            volume_24h_usd: 10_000.0,
        }
    }

    #[test]
    fn keypair_json_round_trips_and_rejects_bad_input() {
        let keypair = Keypair::new();
        let json = serde_json::to_string(&keypair.to_bytes().to_vec()).expect("json");
        let parsed = parse_keypair_json(&json).expect("parses");
        assert_eq!(parsed.pubkey(), keypair.pubkey());
        assert!(parse_keypair_json("[1,2,3]").is_none());
        assert!(parse_keypair_json("not json").is_none());
    }

    #[test]
    fn confidence_comes_from_the_engine() {
        let thin = build_updates(&[row(MINT_A, Some(0.01), 5_000.0)]);
        let deep = build_updates(&[
            row(MINT_B, Some(0.01), 900_000.0),
            row(MINT_B, Some(0.01), 400_000.0),
        ]);
        assert!(deep[0].values.confidence > thin[0].values.confidence);
        assert_ne!(thin[0].values.confidence, 50);
    }

    #[test]
    fn deepest_tokens_come_first() {
        let updates = build_updates(&[
            row(MINT_A, Some(0.01), 10_000.0),
            row(MINT_B, Some(0.01), 900_000.0),
        ]);
        assert_eq!(updates[0].mint.to_string(), MINT_B);
    }

    #[test]
    fn every_pool_in_the_batch_adds_depth() {
        let one = build_updates(&[row(MINT_A, Some(0.01), 50_000.0)]);
        let three = build_updates(&[
            row(MINT_A, Some(0.01), 50_000.0),
            row(MINT_A, Some(0.01), 400_000.0),
            row(MINT_A, Some(0.01), 20_000.0),
        ]);
        assert_eq!(one.len(), 1);
        assert_eq!(three.len(), 1);
        assert!(three[0].values.haircut_bps[3] < one[0].values.haircut_bps[3]);
        assert!(three[0].values.max_clean_exit_usd >= one[0].values.max_clean_exit_usd);
    }

    #[test]
    fn curves_are_nondecreasing_and_bounded() {
        let updates = build_updates(&[row(MINT_A, Some(0.0067), 30_000.0)]);
        let curve = updates[0].values.haircut_bps;
        assert!(curve.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(curve.iter().all(|value| *value <= 10_000));
        assert_eq!(updates[0].values.spot_price_micro_usd, 6_700);
    }

    #[test]
    fn skips_mints_without_price_pools_or_a_valid_key() {
        let updates = build_updates(&[
            row(MINT_A, None, 50_000.0),
            row(MINT_B, Some(1.0), 0.0),
            row("not-a-key", Some(1.0), 50_000.0),
        ]);
        assert!(updates.is_empty());
    }

    #[test]
    fn prices_below_one_micro_usd_are_skipped_not_rounded_up() {
        assert!(build_updates(&[row(MINT_A, Some(0.000_000_01), 50_000.0)]).is_empty());
        assert_eq!(
            build_updates(&[row(MINT_A, Some(0.000_003), 50_000.0)])[0]
                .values
                .spot_price_micro_usd,
            3
        );
    }
}
