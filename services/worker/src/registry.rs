//! Registry keeper core: idempotency, transaction packing and retry, behind a small RPC trait
//! so every rule can be tested with a fake.

use anchor_lang::{AccountDeserialize, InstructionData, ToAccountMetas};
use depth_registry::{TokenDepth, UpsertDepthArgs, accounts, instruction};
use solana_sdk::{
    compute_budget::ComputeBudgetInstruction,
    hash::Hash,
    instruction::Instruction,
    pubkey::Pubkey,
    signature::{Keypair, Signature, Signer},
    transaction::Transaction,
};
use solana_system_interface::program as system_program;
use std::time::Duration;

/// Solana's packet limit for a serialized transaction.
pub const MAX_TX_BYTES: usize = 1232;
/// Measured on devnet: about 9,800 CU to create a depth account and 7,400 to update one.
pub const CU_PER_UPSERT: u32 = 20_000;
/// Headroom for the two compute budget instructions.
pub const CU_BASE: u32 = 1_000;
pub const MAX_CU_PER_TX: u32 = 1_400_000;
/// Priority fee bounds in micro lamports per compute unit.
pub const MIN_PRIORITY_FEE: u64 = 1_000;
pub const MAX_PRIORITY_FEE: u64 = 200_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DepthValues {
    pub spot_price_micro_usd: u64,
    pub haircut_bps: [u16; 4],
    pub max_clean_exit_usd: u64,
    pub confidence: u8,
    pub flags: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannedUpdate {
    pub mint: Pubkey,
    pub values: DepthValues,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnChainDepth {
    pub values: DepthValues,
    pub updated_unix: i64,
    pub updated_slot: u64,
}

/// When an update is worth paying for.
#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// Relative spot price change that forces an update.
    pub price_rel: f64,
    /// Absolute change in any haircut, in basis points.
    pub haircut_bps: u16,
    /// Relative change in the max clean exit.
    pub clean_rel: f64,
    /// Accounts older than this are refreshed even if nothing moved.
    pub max_age_secs: i64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            price_rel: 0.005,
            haircut_bps: 10,
            clean_rel: 0.01,
            max_age_secs: 3_600,
        }
    }
}

fn relative_change(old: u64, new: u64) -> f64 {
    if old == 0 {
        return if new == 0 { 0.0 } else { f64::INFINITY };
    }
    (new as f64 - old as f64).abs() / old as f64
}

/// True when there is no account yet, the account is stale, or a value moved past a threshold.
pub fn needs_update(
    new: &DepthValues,
    existing: Option<&OnChainDepth>,
    now_unix: i64,
    thresholds: &Thresholds,
) -> bool {
    let Some(current) = existing else {
        return true;
    };
    let old = &current.values;
    now_unix.saturating_sub(current.updated_unix) >= thresholds.max_age_secs
        || relative_change(old.spot_price_micro_usd, new.spot_price_micro_usd)
            >= thresholds.price_rel
        || old
            .haircut_bps
            .iter()
            .zip(new.haircut_bps.iter())
            .any(|(left, right)| left.abs_diff(*right) >= thresholds.haircut_bps)
        || relative_change(old.max_clean_exit_usd, new.max_clean_exit_usd) >= thresholds.clean_rel
        || old.confidence != new.confidence
        || old.flags != new.flags
}

/// Decodes a depth account, checking the Anchor discriminator.
pub fn decode_depth(data: &[u8]) -> Option<OnChainDepth> {
    let account = TokenDepth::try_deserialize(&mut &data[..]).ok()?;
    Some(OnChainDepth {
        values: DepthValues {
            spot_price_micro_usd: account.spot_price_micro_usd,
            haircut_bps: account.haircut_bps,
            max_clean_exit_usd: account.max_clean_exit_usd,
            confidence: account.confidence,
            flags: account.flags,
        },
        updated_unix: account.updated_unix,
        updated_slot: account.updated_slot,
    })
}

pub fn config_address(program_id: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"config"], program_id).0
}

pub fn depth_address(program_id: &Pubkey, mint: &Pubkey) -> Pubkey {
    Pubkey::find_program_address(&[b"depth", mint.as_ref()], program_id).0
}

pub fn upsert_instruction(
    program_id: Pubkey,
    authority: Pubkey,
    update: &PlannedUpdate,
    slot: u64,
    unix: i64,
) -> Instruction {
    let args = UpsertDepthArgs {
        updated_slot: slot,
        updated_unix: unix,
        spot_price_micro_usd: update.values.spot_price_micro_usd,
        haircut_bps: update.values.haircut_bps,
        max_clean_exit_usd: update.values.max_clean_exit_usd,
        confidence: update.values.confidence,
        flags: update.values.flags,
    };
    Instruction {
        program_id,
        accounts: accounts::UpsertDepth {
            config: config_address(&program_id),
            authority,
            token_depth: depth_address(&program_id, &update.mint),
            mint: update.mint,
            system_program: system_program::ID,
        }
        .to_account_metas(None),
        data: instruction::UpsertDepth { args }.data(),
    }
}

pub fn compute_limit(upserts: usize) -> u32 {
    (CU_BASE + CU_PER_UPSERT * upserts as u32).min(MAX_CU_PER_TX)
}

/// Full transaction for a batch: compute limit, priority fee, then one upsert per token.
pub fn build_transaction(
    program_id: Pubkey,
    payer: &Keypair,
    batch: &[PlannedUpdate],
    slot: u64,
    unix: i64,
    priority_fee: u64,
    blockhash: Hash,
) -> Transaction {
    let mut instructions = vec![
        ComputeBudgetInstruction::set_compute_unit_limit(compute_limit(batch.len())),
        ComputeBudgetInstruction::set_compute_unit_price(priority_fee),
    ];
    instructions.extend(
        batch
            .iter()
            .map(|update| upsert_instruction(program_id, payer.pubkey(), update, slot, unix)),
    );
    Transaction::new_signed_with_payer(&instructions, Some(&payer.pubkey()), &[payer], blockhash)
}

fn serialized_len(transaction: &Transaction) -> usize {
    bincode::serialized_size(transaction).map_or(usize::MAX, |size| size as usize)
}

/// Greedy packing: add updates to a transaction while it stays under the byte and compute limits.
pub fn pack(
    program_id: Pubkey,
    payer: &Keypair,
    updates: &[PlannedUpdate],
) -> Vec<Vec<PlannedUpdate>> {
    let mut batches: Vec<Vec<PlannedUpdate>> = Vec::new();
    let mut current: Vec<PlannedUpdate> = Vec::new();
    for update in updates {
        current.push(*update);
        let probe = build_transaction(
            program_id,
            payer,
            &current,
            u64::MAX,
            i64::MAX,
            MAX_PRIORITY_FEE,
            Hash::default(),
        );
        let fits = serialized_len(&probe) <= MAX_TX_BYTES
            && CU_BASE + CU_PER_UPSERT * current.len() as u32 <= MAX_CU_PER_TX;
        if !fits {
            current.pop();
            if !current.is_empty() {
                batches.push(std::mem::take(&mut current));
            }
            current.push(*update);
        }
    }
    if !current.is_empty() {
        batches.push(current);
    }
    batches
}

/// Median of recent fees, clamped to a sane range. Devnet often reports zero.
pub fn choose_priority_fee(recent: &[u64]) -> u64 {
    let mut fees = recent.to_vec();
    fees.sort_unstable();
    let median = fees.get(fees.len() / 2).copied().unwrap_or(0);
    median.clamp(MIN_PRIORITY_FEE, MAX_PRIORITY_FEE)
}

#[derive(Debug, Clone, PartialEq)]
pub enum SendError {
    /// Expired blockhash, timeouts, rate limits: worth retrying the same batch.
    Transient(String),
    /// The program or runtime rejected the transaction: retrying the same batch will not help.
    Rejected(String),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Transient(message) => write!(formatter, "transient: {message}"),
            Self::Rejected(message) => write!(formatter, "rejected: {message}"),
        }
    }
}

pub trait RegistryRpc {
    fn latest_blockhash(&self) -> Result<Hash, String>;
    fn slot(&self) -> Result<u64, String>;
    fn balance(&self, address: &Pubkey) -> Result<u64, String>;
    /// Raw account data for each key, `None` when the account does not exist.
    fn accounts(&self, keys: &[Pubkey]) -> Result<Vec<Option<Vec<u8>>>, String>;
    /// Recent prioritization fees in micro lamports per compute unit.
    fn recent_priority_fees(&self, writable: &[Pubkey]) -> Result<Vec<u64>, String>;
    /// Sends and waits for confirmation. Returns the signature and the slot it landed in.
    fn send_and_confirm(&self, transaction: &Transaction) -> Result<(Signature, u64), SendError>;
}

#[derive(Debug, Clone, Copy)]
pub struct RetryPolicy {
    pub attempts: u32,
    pub base_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            base_delay: Duration::from_millis(800),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub mint: Pubkey,
    pub result: Result<(String, u64), String>,
}

/// Sends one batch with a fresh blockhash per attempt and exponential backoff on transient errors.
/// Everything a cycle's sends share.
pub struct SendContext<'a> {
    pub payer: &'a Keypair,
    pub program_id: Pubkey,
    pub unix: i64,
    pub priority_fee: u64,
    pub policy: RetryPolicy,
    pub sleep: &'a dyn Fn(Duration),
}

fn send_batch<R: RegistryRpc>(
    rpc: &R,
    context: &SendContext<'_>,
    batch: &[PlannedUpdate],
) -> Result<(Signature, u64), SendError> {
    let SendContext {
        payer,
        program_id,
        unix,
        priority_fee,
        policy,
        sleep,
    } = context;
    let (program_id, unix, priority_fee) = (*program_id, *unix, *priority_fee);
    let mut last = SendError::Transient("no attempt made".to_owned());
    for attempt in 0..policy.attempts.max(1) {
        if attempt > 0 {
            sleep(policy.base_delay.saturating_mul(1 << (attempt - 1)));
        }
        let prepared = rpc
            .slot()
            .and_then(|slot| rpc.latest_blockhash().map(|hash| (slot, hash)));
        let (slot, blockhash) = match prepared {
            Ok(value) => value,
            Err(error) => {
                last = SendError::Transient(error);
                continue;
            }
        };
        let transaction = build_transaction(
            program_id,
            payer,
            batch,
            slot,
            unix,
            priority_fee,
            blockhash,
        );
        match rpc.send_and_confirm(&transaction) {
            Ok(result) => return Ok(result),
            Err(SendError::Rejected(message)) => return Err(SendError::Rejected(message)),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Sends every batch. A batch that fails is split into single updates so one bad token cannot
/// block the others, and each token gets its own outcome.
pub fn submit<R: RegistryRpc>(
    rpc: &R,
    context: &SendContext<'_>,
    batches: &[Vec<PlannedUpdate>],
) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    for batch in batches {
        match send_batch(rpc, context, batch) {
            Ok((signature, slot)) => outcomes.extend(batch.iter().map(|update| Outcome {
                mint: update.mint,
                result: Ok((signature.to_string(), slot)),
            })),
            Err(error) if batch.len() == 1 => outcomes.push(Outcome {
                mint: batch[0].mint,
                result: Err(error.to_string()),
            }),
            Err(_) => {
                for update in batch {
                    let single = std::slice::from_ref(update);
                    let result = send_batch(rpc, context, single)
                        .map(|(signature, slot)| (signature.to_string(), slot))
                        .map_err(|error| error.to_string());
                    outcomes.push(Outcome {
                        mint: update.mint,
                        result,
                    });
                }
            }
        }
    }
    outcomes
}

/// Reads current depth accounts in chunks of 100, the RPC limit for getMultipleAccounts.
pub fn read_existing<R: RegistryRpc>(
    rpc: &R,
    program_id: &Pubkey,
    mints: &[Pubkey],
) -> Result<Vec<Option<OnChainDepth>>, String> {
    let mut existing = Vec::with_capacity(mints.len());
    for chunk in mints.chunks(100) {
        let keys: Vec<Pubkey> = chunk
            .iter()
            .map(|mint| depth_address(program_id, mint))
            .collect();
        let accounts = rpc.accounts(&keys)?;
        existing.extend(
            accounts
                .into_iter()
                .map(|data| data.and_then(|bytes| decode_depth(&bytes))),
        );
    }
    Ok(existing)
}

/// depth_registry error names by code, in the order of the program's error enum (6000 onward).
const PROGRAM_ERRORS: [&str; 12] = [
    "Unauthorized",
    "InvalidAuthority",
    "InvalidMintOwner",
    "MintMismatch",
    "InvalidConfidence",
    "InvalidHaircut",
    "DecreasingHaircut",
    "InvalidSpotPrice",
    "OlderSlot",
    "VersionOverflow",
    "OlderTimestamp",
    "InvalidTimestamp",
];

/// Adds the program's error name to a "custom program error: 0x177a" message, so a recorded
/// failure reads "OlderTimestamp (6010)" instead of a bare hex code.
pub fn name_program_error(message: &str) -> String {
    let Some(start) = message.find("custom program error: 0x") else {
        return message.to_owned();
    };
    let hex: String = message[start + "custom program error: 0x".len()..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    match u32::from_str_radix(&hex, 16)
        .ok()
        .and_then(|code| Some((code, PROGRAM_ERRORS.get(code.checked_sub(6000)? as usize)?)))
    {
        Some((code, name)) => format!("{message} ({name}, {code})"),
        None => message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchor_lang::AccountSerialize;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::str::FromStr;

    fn program() -> Pubkey {
        Pubkey::from_str("4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ").expect("program id")
    }

    fn values(price: u64) -> DepthValues {
        DepthValues {
            spot_price_micro_usd: price,
            haircut_bps: [47, 115, 442, 1495],
            max_clean_exit_usd: 10_064,
            confidence: 50,
            flags: 0,
        }
    }

    fn update(price: u64) -> PlannedUpdate {
        PlannedUpdate {
            mint: Pubkey::new_unique(),
            values: values(price),
        }
    }

    struct FakeRpc {
        sends: RefCell<VecDeque<Result<(), SendError>>>,
        sent: RefCell<Vec<usize>>,
        accounts: Vec<Option<Vec<u8>>>,
    }

    impl FakeRpc {
        fn new(script: Vec<Result<(), SendError>>) -> Self {
            Self {
                sends: RefCell::new(script.into()),
                sent: RefCell::new(Vec::new()),
                accounts: Vec::new(),
            }
        }
    }

    impl RegistryRpc for FakeRpc {
        fn latest_blockhash(&self) -> Result<Hash, String> {
            Ok(Hash::new_unique())
        }
        fn slot(&self) -> Result<u64, String> {
            Ok(530_000_000)
        }
        fn balance(&self, _address: &Pubkey) -> Result<u64, String> {
            Ok(1_000_000_000)
        }
        fn accounts(&self, keys: &[Pubkey]) -> Result<Vec<Option<Vec<u8>>>, String> {
            Ok(keys
                .iter()
                .enumerate()
                .map(|(index, _)| self.accounts.get(index).cloned().flatten())
                .collect())
        }
        fn recent_priority_fees(&self, _writable: &[Pubkey]) -> Result<Vec<u64>, String> {
            Ok(vec![0, 0, 0])
        }
        fn send_and_confirm(
            &self,
            transaction: &Transaction,
        ) -> Result<(Signature, u64), SendError> {
            // Two compute budget instructions, then one upsert per token.
            self.sent
                .borrow_mut()
                .push(transaction.message.instructions.len() - 2);
            match self.sends.borrow_mut().pop_front().unwrap_or(Ok(())) {
                Ok(()) => Ok((Signature::new_unique(), 530_000_001)),
                Err(error) => Err(error),
            }
        }
    }

    fn no_sleep(_: Duration) {}

    #[test]
    fn packs_within_the_byte_limit_and_keeps_order() {
        let payer = Keypair::new();
        let updates: Vec<PlannedUpdate> = (0..51).map(|index| update(6_000 + index)).collect();
        let batches = pack(program(), &payer, &updates);
        assert!(batches.len() > 1);
        assert_eq!(batches.iter().map(Vec::len).sum::<usize>(), 51);
        let flattened: Vec<Pubkey> = batches.iter().flatten().map(|item| item.mint).collect();
        assert_eq!(
            flattened,
            updates.iter().map(|item| item.mint).collect::<Vec<_>>()
        );
        for batch in &batches {
            let transaction = build_transaction(
                program(),
                &payer,
                batch,
                u64::MAX,
                i64::MAX,
                MAX_PRIORITY_FEE,
                Hash::default(),
            );
            assert!(serialized_len(&transaction) <= MAX_TX_BYTES);
            assert!(compute_limit(batch.len()) <= MAX_CU_PER_TX);
        }
        // Packing is greedy: every batch but the last is full.
        let first = &batches[0];
        let mut larger = first.clone();
        larger.push(batches[1][0]);
        let probe = build_transaction(
            program(),
            &payer,
            &larger,
            u64::MAX,
            i64::MAX,
            MAX_PRIORITY_FEE,
            Hash::default(),
        );
        assert!(serialized_len(&probe) > MAX_TX_BYTES);
    }

    #[test]
    fn retries_transient_errors_then_succeeds() {
        let rpc = FakeRpc::new(vec![
            Err(SendError::Transient("Blockhash not found".to_owned())),
            Err(SendError::Transient("timeout".to_owned())),
            Ok(()),
        ]);
        let slept = RefCell::new(Vec::new());
        let payer = Keypair::new();
        let batch = vec![update(1), update(2)];
        let outcomes = submit(
            &rpc,
            &SendContext {
                payer: &payer,
                program_id: program(),
                unix: 1,
                priority_fee: MIN_PRIORITY_FEE,
                policy: RetryPolicy::default(),
                sleep: &|delay| slept.borrow_mut().push(delay),
            },
            std::slice::from_ref(&batch),
        );
        assert!(outcomes.iter().all(|outcome| outcome.result.is_ok()));
        assert_eq!(rpc.sent.borrow().as_slice(), &[2, 2, 2]);
        assert_eq!(
            slept.borrow().as_slice(),
            &[Duration::from_millis(800), Duration::from_millis(1600)]
        );
    }

    #[test]
    fn rejected_batch_is_split_so_one_bad_token_fails_alone() {
        let rpc = FakeRpc::new(vec![
            Err(SendError::Rejected("OlderSlot".to_owned())),
            Ok(()),
            Err(SendError::Rejected("OlderSlot".to_owned())),
            Ok(()),
        ]);
        let payer = Keypair::new();
        let batch = vec![update(1), update(2), update(3)];
        let outcomes = submit(
            &rpc,
            &SendContext {
                payer: &payer,
                program_id: program(),
                unix: 1,
                priority_fee: MIN_PRIORITY_FEE,
                policy: RetryPolicy::default(),
                sleep: &no_sleep,
            },
            std::slice::from_ref(&batch),
        );
        assert_eq!(rpc.sent.borrow().as_slice(), &[3, 1, 1, 1]);
        assert!(outcomes[0].result.is_ok());
        assert!(
            outcomes[1]
                .result
                .as_ref()
                .is_err_and(|error| error.contains("OlderSlot"))
        );
        assert!(outcomes[2].result.is_ok());
        assert_eq!(
            outcomes
                .iter()
                .map(|outcome| outcome.mint)
                .collect::<Vec<_>>(),
            batch.iter().map(|item| item.mint).collect::<Vec<_>>()
        );
    }

    #[test]
    fn gives_up_after_the_attempt_limit() {
        let rpc = FakeRpc::new(vec![Err(SendError::Transient("timeout".to_owned())); 8]);
        let payer = Keypair::new();
        let outcomes = submit(
            &rpc,
            &SendContext {
                payer: &payer,
                program_id: program(),
                unix: 1,
                priority_fee: MIN_PRIORITY_FEE,
                policy: RetryPolicy::default(),
                sleep: &no_sleep,
            },
            &[vec![update(1)]],
        );
        assert_eq!(rpc.sent.borrow().len(), 4);
        assert!(
            outcomes[0]
                .result
                .as_ref()
                .is_err_and(|error| error.contains("timeout"))
        );
    }

    #[test]
    fn idempotency_skips_small_recent_changes() {
        let thresholds = Thresholds::default();
        let current = OnChainDepth {
            values: values(6_600),
            updated_unix: 1_000,
            updated_slot: 1,
        };
        assert!(needs_update(&values(6_600), None, 1_000, &thresholds));
        assert!(!needs_update(
            &values(6_620),
            Some(&current),
            1_600,
            &thresholds
        ));
        assert!(needs_update(
            &values(6_700),
            Some(&current),
            1_600,
            &thresholds
        ));
        assert!(needs_update(
            &values(6_600),
            Some(&current),
            1_000 + 3_600,
            &thresholds
        ));
        let mut moved = values(6_600);
        moved.haircut_bps[3] += 10;
        assert!(needs_update(&moved, Some(&current), 1_600, &thresholds));
        moved.haircut_bps[3] -= 1;
        assert!(!needs_update(&moved, Some(&current), 1_600, &thresholds));
        let mut flagged = values(6_600);
        flagged.flags = 1;
        assert!(needs_update(&flagged, Some(&current), 1_600, &thresholds));
    }

    #[test]
    fn decodes_onchain_accounts_and_rejects_foreign_data() {
        let account = TokenDepth {
            mint: Pubkey::new_unique(),
            updated_slot: 42,
            updated_unix: 1_700_000_000,
            spot_price_micro_usd: 6_563,
            haircut_bps: [47, 115, 442, 1495],
            max_clean_exit_usd: 10_064,
            confidence: 50,
            flags: 0,
            version: 5,
            bump: 254,
        };
        let mut bytes = Vec::new();
        account.try_serialize(&mut bytes).expect("serialize");
        let decoded = decode_depth(&bytes).expect("decodes");
        assert_eq!(decoded.values.spot_price_micro_usd, 6_563);
        assert_eq!(decoded.updated_slot, 42);
        assert!(decode_depth(&[0_u8; 100]).is_none());
        let mut rpc = FakeRpc::new(Vec::new());
        rpc.accounts = vec![Some(bytes), None];
        let existing = read_existing(
            &rpc,
            &program(),
            &[Pubkey::new_unique(), Pubkey::new_unique()],
        )
        .expect("reads");
        assert!(existing[0].is_some() && existing[1].is_none());
    }

    #[test]
    fn priority_fee_uses_the_median_within_bounds() {
        assert_eq!(choose_priority_fee(&[]), MIN_PRIORITY_FEE);
        assert_eq!(choose_priority_fee(&[0, 0, 0]), MIN_PRIORITY_FEE);
        assert_eq!(choose_priority_fee(&[2_000, 50_000, 9_000]), 9_000);
        assert_eq!(choose_priority_fee(&[10_000_000]), MAX_PRIORITY_FEE);
    }

    #[test]
    fn program_errors_are_named_including_the_new_timestamp_codes() {
        assert_eq!(
            name_program_error("Error processing Instruction 1: custom program error: 0x177a"),
            "Error processing Instruction 1: custom program error: 0x177a (OlderTimestamp, 6010)"
        );
        assert!(
            name_program_error("custom program error: 0x177b")
                .ends_with("(InvalidTimestamp, 6011)")
        );
        assert!(name_program_error("custom program error: 0x1778").ends_with("(OlderSlot, 6008)"));
        assert_eq!(
            name_program_error("custom program error: 0x1"),
            "custom program error: 0x1"
        );
        assert_eq!(
            name_program_error("blockhash not found"),
            "blockhash not found"
        );
    }
}
