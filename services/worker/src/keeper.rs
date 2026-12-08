use anchor_lang::{InstructionData, ToAccountMetas};
use cashout_engine::{ExitInput, PoolSnapshot, estimate};
use cashout_worker::ingest;
use depth_registry::{UpsertDepthArgs, accounts, instruction};
use solana_client::rpc_client::RpcClient;
use solana_sdk::{
    commitment_config::CommitmentConfig,
    instruction::Instruction,
    pubkey::Pubkey,
    signature::{Keypair, Signer, read_keypair_file},
    transaction::Transaction,
};
use solana_system_interface::program as system_program;
use sqlx::{PgPool, Row, postgres::PgPoolOptions};
use std::{collections::BTreeMap, env, str::FromStr, sync::Arc, time::Duration};

const PROGRAM_ID: &str = "4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ";
const SIZES: [f64; 4] = [1_000.0, 5_000.0, 25_000.0, 100_000.0];
const MAX_MINTS_PER_CYCLE: usize = 100;
// Upper bounds per phase. A stalled network read is logged and the cycle moves on.
const INGEST_TIMEOUT: Duration = Duration::from_secs(300);
const DB_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug)]
struct RegistryUpdate {
    mint: Pubkey,
    spot_price_micro_usd: u64,
    haircut_bps: [u16; 4],
    max_clean_exit_usd: u64,
    confidence: u8,
    flags: u16,
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let database_url = env::var("DATABASE_URL")?;
    // Registry writes go to devnet only. SOLANA_RPC_URL is mainnet and is never used for writes.
    let rpc_url = env::var("REGISTRY_RPC_URL")
        .map_err(|_| "REGISTRY_RPC_URL must be set to a devnet RPC for registry writes")?;
    let keypair_path = env::var("KEEPER_KEYPAIR_PATH")?;
    let payer = Arc::new(
        read_keypair_file(&keypair_path).map_err(|error| format!("keeper keypair: {error}"))?,
    );
    let db = PgPoolOptions::new()
        .max_connections(4)
        .acquire_timeout(DB_TIMEOUT)
        // Serverless Postgres drops idle sockets; recycle connections before that happens.
        .idle_timeout(Duration::from_secs(120))
        .max_lifetime(Duration::from_secs(900))
        .connect(&database_url)
        .await
        .map_err(|_| "database connection failed")?;
    let rpc = RpcClient::new_with_commitment(rpc_url, CommitmentConfig::confirmed());
    let program_id = Pubkey::from_str(PROGRAM_ID)?;
    ensure_config(&rpc, payer.as_ref(), program_id)?;
    let interval = env::var("KEEPER_INTERVAL_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(300);
    // Optional bound for supervised runs. Unset means run forever.
    let max_cycles = env::var("KEEPER_MAX_CYCLES")
        .ok()
        .and_then(|value| value.parse::<u64>().ok());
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
        let updates = match tokio::time::timeout(DB_TIMEOUT, collect_updates(&db)).await {
            Ok(Ok(updates)) => updates,
            Ok(Err(error)) => {
                eprintln!("keeper: cycle={cycle} reading snapshots failed: {error}");
                Vec::new()
            }
            Err(_) => {
                eprintln!("keeper: cycle={cycle} reading snapshots timed out");
                Vec::new()
            }
        };
        let (mut confirmed, mut failed) = (0_u32, 0_u32);
        for update in updates {
            let mint = update.mint.to_string();
            let record = match submit_update(&rpc, payer.as_ref(), program_id, update) {
                Ok((signature, slot)) => {
                    confirmed += 1;
                    sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error) VALUES ($1, $2, $3, now(), 'confirmed', NULL)")
                        .bind(mint.clone())
                        .bind(signature)
                        .bind(i64::try_from(slot).unwrap_or(i64::MAX))
                }
                Err(error) => {
                    failed += 1;
                    eprintln!("keeper: update for {mint} failed: {error}");
                    sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error) VALUES ($1, '', 0, now(), 'failed', $2)")
                        .bind(mint.clone())
                        .bind(error.to_string())
                }
            };
            match tokio::time::timeout(DB_TIMEOUT, record.execute(&db)).await {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => eprintln!("keeper: recording {mint} failed: {error}"),
                Err(_) => eprintln!("keeper: recording {mint} timed out"),
            }
        }
        println!("keeper: cycle={cycle} confirmed={confirmed} failed={failed}");
        if max_cycles.is_some_and(|limit| cycle >= limit) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;
    }
}

/// One row of the latest snapshot batch for a mint.
struct SnapshotRow {
    mint: String,
    price_usd: Option<f64>,
    reserve_usd: f64,
    volume_24h_usd: f64,
}

async fn collect_updates(db: &PgPool) -> Result<Vec<RegistryUpdate>, Box<dyn std::error::Error>> {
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
            });
        }
    }
    by_mint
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
            let haircut_bps = SIZES.map(|size| {
                let result = estimate(&ExitInput {
                    spot_price_usd: spot,
                    position_usd: size,
                    pools: pools.clone(),
                    flags: Default::default(),
                });
                (result.haircut_pct * 100.0).round().clamp(0.0, 10_000.0) as u16
            });
            let clean = estimate(&ExitInput {
                spot_price_usd: spot,
                position_usd: 100_000.0,
                pools: pools.clone(),
                flags: Default::default(),
            })
            .max_clean_exit_usd;
            Some(RegistryUpdate {
                mint,
                spot_price_micro_usd: spot_price_micro_usd as u64,
                haircut_bps,
                max_clean_exit_usd: clean.round().max(0.0) as u64,
                confidence: 50,
                flags: 0,
            })
        })
        .take(MAX_MINTS_PER_CYCLE)
        .collect()
}

fn ensure_config(
    rpc: &RpcClient,
    payer: &Keypair,
    program_id: Pubkey,
) -> Result<(), Box<dyn std::error::Error>> {
    let (config, _) = Pubkey::find_program_address(&[b"config"], &program_id);
    if rpc.get_account(&config).is_ok() {
        return Ok(());
    }
    let data = instruction::InitializeConfig {}.data();
    let accounts = accounts::InitializeConfig {
        config,
        authority: payer.pubkey(),
        system_program: system_program::ID,
    }
    .to_account_metas(None);
    let instruction = Instruction {
        program_id,
        accounts,
        data,
    };
    let blockhash = rpc.get_latest_blockhash()?;
    let transaction = Transaction::new_signed_with_payer(
        &[instruction],
        Some(&payer.pubkey()),
        &[payer],
        blockhash,
    );
    rpc.send_and_confirm_transaction(&transaction)?;
    Ok(())
}

fn submit_update(
    rpc: &RpcClient,
    payer: &Keypair,
    program_id: Pubkey,
    update: RegistryUpdate,
) -> Result<(String, u64), Box<dyn std::error::Error>> {
    let (config, _) = Pubkey::find_program_address(&[b"config"], &program_id);
    let (token_depth, _) =
        Pubkey::find_program_address(&[b"depth", update.mint.as_ref()], &program_id);
    let args = UpsertDepthArgs {
        updated_slot: rpc.get_slot()?,
        updated_unix: chrono::Utc::now().timestamp(),
        spot_price_micro_usd: update.spot_price_micro_usd,
        haircut_bps: update.haircut_bps,
        max_clean_exit_usd: update.max_clean_exit_usd,
        confidence: update.confidence,
        flags: update.flags,
    };
    let data = instruction::UpsertDepth { args }.data();
    let accounts = accounts::UpsertDepth {
        config,
        authority: payer.pubkey(),
        token_depth,
        mint: update.mint,
        system_program: system_program::ID,
    }
    .to_account_metas(None);
    let instruction = Instruction {
        program_id,
        accounts,
        data,
    };
    let blockhash = rpc.get_latest_blockhash()?;
    let transaction = Transaction::new_signed_with_payer(
        &[instruction],
        Some(&payer.pubkey()),
        &[payer],
        blockhash,
    );
    let signature = rpc.send_and_confirm_transaction(&transaction)?;
    Ok((signature.to_string(), args.updated_slot))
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
    fn every_pool_in_the_batch_adds_depth() {
        let one = build_updates(&[row(MINT_A, Some(0.01), 50_000.0)]);
        let three = build_updates(&[
            row(MINT_A, Some(0.01), 50_000.0),
            row(MINT_A, Some(0.01), 400_000.0),
            row(MINT_A, Some(0.01), 20_000.0),
        ]);
        assert_eq!(one.len(), 1);
        assert_eq!(three.len(), 1);
        assert!(three[0].haircut_bps[3] < one[0].haircut_bps[3]);
        assert!(three[0].max_clean_exit_usd >= one[0].max_clean_exit_usd);
    }

    #[test]
    fn curves_are_nondecreasing_and_bounded() {
        let updates = build_updates(&[row(MINT_A, Some(0.0067), 30_000.0)]);
        let curve = updates[0].haircut_bps;
        assert!(curve.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(curve.iter().all(|value| *value <= 10_000));
        assert_eq!(updates[0].spot_price_micro_usd, 6_700);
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
            build_updates(&[row(MINT_A, Some(0.000_003), 50_000.0)])[0].spot_price_micro_usd,
            3
        );
    }
}
