//! Fuzzes depth update checks with arbitrary arguments and stored records: stale slots and
//! timestamps, zero and huge depth, mismatched mints and version overflow. Any accepted update
//! must satisfy every rule, and must advance the version by exactly one.
#![no_main]

use anchor_lang::prelude::Pubkey;
use depth_registry::{Stored, UpsertDepthArgs, check_update};
use libfuzzer_sys::fuzz_target;

fn take<const N: usize>(data: &[u8], offset: &mut usize) -> [u8; N] {
    let mut out = [0u8; N];
    for byte in out.iter_mut() {
        *byte = data.get(*offset).copied().unwrap_or(0);
        *offset += 1;
    }
    out
}

fuzz_target!(|data: &[u8]| {
    let mut offset = 0;
    let args = UpsertDepthArgs {
        updated_slot: u64::from_le_bytes(take(data, &mut offset)),
        updated_unix: i64::from_le_bytes(take(data, &mut offset)),
        spot_price_micro_usd: u64::from_le_bytes(take(data, &mut offset)),
        haircut_bps: [
            u16::from_le_bytes(take(data, &mut offset)),
            u16::from_le_bytes(take(data, &mut offset)),
            u16::from_le_bytes(take(data, &mut offset)),
            u16::from_le_bytes(take(data, &mut offset)),
        ],
        max_clean_exit_usd: u64::from_le_bytes(take(data, &mut offset)),
        confidence: take::<1>(data, &mut offset)[0],
        flags: u16::from_le_bytes(take(data, &mut offset)),
    };
    let flags = take::<1>(data, &mut offset)[0];
    let mint = Pubkey::new_from_array([7; 32]);
    let stored_mint = match flags % 3 {
        0 => Pubkey::default(),
        1 => mint,
        _ => Pubkey::new_from_array([9; 32]),
    };
    let stored = Stored {
        mint: stored_mint,
        updated_slot: u64::from_le_bytes(take(data, &mut offset)),
        updated_unix: i64::from_le_bytes(take(data, &mut offset)),
        version: u64::from_le_bytes(take(data, &mut offset)),
    };
    if let Ok(version) = check_update(&stored, &mint, &args) {
        assert!(args.spot_price_micro_usd > 0);
        assert!(args.confidence <= 100);
        assert!(args.haircut_bps.iter().all(|value| *value <= 10_000));
        assert!(args.haircut_bps.windows(2).all(|pair| pair[1] >= pair[0]));
        assert!(args.updated_unix > 0);
        if stored.mint != Pubkey::default() {
            assert_eq!(stored.mint, mint);
            assert!(args.updated_slot >= stored.updated_slot);
            assert!(args.updated_unix >= stored.updated_unix);
        }
        assert_eq!(Some(version), stored.version.checked_add(1));
    }
});
