//! Property tests for depth updates: an update is accepted exactly when every rule holds, and
//! an accepted update always advances the version by one.

use anchor_lang::prelude::Pubkey;
use depth_registry::{check_update, RegistryError, Stored, UpsertDepthArgs};
use proptest::prelude::*;

fn any_args() -> impl Strategy<Value = UpsertDepthArgs> {
    (
        any::<u64>(),
        any::<i64>(),
        any::<u64>(),
        any::<[u16; 4]>(),
        any::<u64>(),
        any::<u8>(),
        any::<u16>(),
    )
        .prop_map(
            |(
                updated_slot,
                updated_unix,
                spot_price_micro_usd,
                haircut_bps,
                max_clean_exit_usd,
                confidence,
                flags,
            )| UpsertDepthArgs {
                updated_slot,
                updated_unix,
                spot_price_micro_usd,
                haircut_bps,
                max_clean_exit_usd,
                confidence,
                flags,
            },
        )
}

/// Arguments that pass every field rule, with any depth and flags.
fn valid_args() -> impl Strategy<Value = UpsertDepthArgs> {
    (
        any::<u64>(),
        1..i64::MAX,
        1..u64::MAX,
        proptest::array::uniform4(0u16..=10_000),
        any::<u64>(),
        0u8..=100,
        any::<u16>(),
    )
        .prop_map(
            |(
                updated_slot,
                updated_unix,
                spot_price_micro_usd,
                mut haircut_bps,
                max_clean_exit_usd,
                confidence,
                flags,
            )| {
                haircut_bps.sort_unstable();
                UpsertDepthArgs {
                    updated_slot,
                    updated_unix,
                    spot_price_micro_usd,
                    haircut_bps,
                    max_clean_exit_usd,
                    confidence,
                    flags,
                }
            },
        )
}

fn fields_valid(args: &UpsertDepthArgs) -> bool {
    args.spot_price_micro_usd > 0
        && args.confidence <= 100
        && args.haircut_bps.iter().all(|value| *value <= 10_000)
        && args.haircut_bps.windows(2).all(|pair| pair[1] >= pair[0])
        && args.updated_unix > 0
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn new_accounts_accept_exactly_the_valid_fields(args in any_args()) {
        let result = check_update(&Stored::default(), &Pubkey::new_unique(), &args);
        prop_assert_eq!(result.is_ok(), fields_valid(&args));
        if let Ok(version) = result {
            prop_assert_eq!(version, 1);
        }
    }

    #[test]
    fn existing_accounts_never_go_back_in_slot_or_time(
        args in valid_args(),
        stored_slot in any::<u64>(),
        stored_unix in 1..i64::MAX,
        version in any::<u64>(),
    ) {
        let mint = Pubkey::new_unique();
        let stored = Stored { mint, updated_slot: stored_slot, updated_unix: stored_unix, version };
        let result = check_update(&stored, &mint, &args);
        match result {
            Ok(next) => {
                prop_assert!(args.updated_slot >= stored_slot);
                prop_assert!(args.updated_unix >= stored_unix);
                prop_assert_eq!(next, version + 1);
            }
            Err(RegistryError::OlderSlot) => prop_assert!(args.updated_slot < stored_slot),
            Err(RegistryError::OlderTimestamp) => prop_assert!(args.updated_slot >= stored_slot && args.updated_unix < stored_unix),
            Err(RegistryError::VersionOverflow) => prop_assert_eq!(version, u64::MAX),
            Err(_) => prop_assert!(false, "valid fields were rejected for another reason"),
        }
    }

    #[test]
    fn a_stored_record_never_accepts_another_mint(args in valid_args()) {
        let stored = Stored { mint: Pubkey::new_unique(), updated_slot: 0, updated_unix: 1, version: 0 };
        prop_assert!(matches!(check_update(&stored, &Pubkey::new_unique(), &args), Err(RegistryError::MintMismatch)));
    }
}
