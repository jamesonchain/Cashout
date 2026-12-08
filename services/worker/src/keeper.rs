use anchor_lang::{InstructionData, ToAccountMetas};
use cashout_engine::{ExitInput, PoolSnapshot, estimate};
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
use sqlx::{PgPool, Row};
use std::{env, str::FromStr, sync::Arc, time::Duration};

const PROGRAM_ID: &str = "4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ";
const SIZES: [f64; 4] = [1_000.0, 5_000.0, 25_000.0, 100_000.0];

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
    let db = PgPool::connect(&database_url).await?;
    let rpc = RpcClient::new_with_commitment(rpc_url, CommitmentConfig::confirmed());
    let program_id = Pubkey::from_str(PROGRAM_ID)?;
    ensure_config(&rpc, payer.as_ref(), program_id)?;
    let interval = env::var("KEEPER_INTERVAL_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(300);
    loop {
        let updates = collect_updates(&db).await?;
        for update in updates {
            let mint = update.mint.to_string();
            match submit_update_with_retry(&rpc, payer.as_ref(), program_id, update) {
                Ok((signature, slot)) => {
                    sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error) VALUES ($1, $2, $3, now(), 'confirmed', NULL)")
                        .bind(mint)
                        .bind(signature)
                        .bind(i64::try_from(slot).unwrap_or(i64::MAX))
                        .execute(&db)
                        .await?;
                }
                Err(error) => {
                    sqlx::query("INSERT INTO registry_updates (mint, signature, slot, updated_at, status, error) VALUES ($1, '', 0, now(), 'failed', $2)")
                        .bind(mint)
                        .bind(error.to_string())
                        .execute(&db)
                        .await?;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(interval)).await;
    }
}

async fn collect_updates(db: &PgPool) -> Result<Vec<RegistryUpdate>, Box<dyn std::error::Error>> {
    let rows = sqlx::query("SELECT DISTINCT ON (mint) mint, price_usd::text, reserve_usd::text, volume_24h_usd::text FROM pool_snapshots WHERE price_usd IS NOT NULL ORDER BY mint, captured_at DESC LIMIT 100")
        .fetch_all(db).await?;
    let mut updates = Vec::new();
    for row in rows {
        let mint = match row
            .try_get::<String, _>("mint")
            .ok()
            .and_then(|value| Pubkey::from_str(&value).ok())
        {
            Some(value) => value,
            None => continue,
        };
        let spot = row
            .try_get::<String, _>("price_usd")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite() && *value > 0.0);
        let reserve = row
            .try_get::<String, _>("reserve_usd")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        let volume = row
            .try_get::<String, _>("volume_24h_usd")
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0);
        let spot = match spot {
            Some(value) => value,
            None => continue,
        };
        let pools = vec![PoolSnapshot {
            reserve_usd: reserve,
            fee_bps: 30.0,
            effective_depth_factor: 1.0,
            volume_24h_usd: volume,
        }];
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
        updates.push(RegistryUpdate {
            mint,
            spot_price_micro_usd: (spot * 1_000_000.0).round().max(0.0) as u64,
            haircut_bps,
            max_clean_exit_usd: clean.round().max(0.0) as u64,
            confidence: 50,
            flags: 0,
        });
    }
    Ok(updates)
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

fn submit_update_with_retry(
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
