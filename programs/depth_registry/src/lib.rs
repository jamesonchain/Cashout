#![allow(unexpected_cfgs)]

use anchor_lang::prelude::*;
use anchor_spl::{token, token_2022};

#[cfg(all(feature = "mainnet", not(feature = "strict-mint")))]
compile_error!("mainnet builds must enable the strict-mint feature");

declare_id!("4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ");

const CONFIG_SEED: &[u8] = b"config";
const DEPTH_SEED: &[u8] = b"depth";

#[program]
pub mod depth_registry {
    use super::*;

    pub fn initialize_config(ctx: Context<InitializeConfig>) -> Result<()> {
        let config = &mut ctx.accounts.config;
        config.authority = ctx.accounts.authority.key();
        config.bump = ctx.bumps.config;
        Ok(())
    }

    pub fn set_authority(ctx: Context<SetAuthority>, new_authority: Pubkey) -> Result<()> {
        require!(
            new_authority != Pubkey::default(),
            RegistryError::InvalidAuthority
        );
        ctx.accounts.config.authority = new_authority;
        Ok(())
    }

    pub fn upsert_depth(ctx: Context<UpsertDepth>, args: UpsertDepthArgs) -> Result<()> {
        ctx.accounts.validate_mint_owner()?;
        let mint = ctx.accounts.mint.key();
        let depth = &mut ctx.accounts.token_depth;
        // init_if_needed only creates an absent PDA. Existing state is never reset;
        // check_update preserves the stored mint and advances the version safely.
        let stored = Stored {
            mint: depth.mint,
            updated_slot: depth.updated_slot,
            updated_unix: depth.updated_unix,
            version: depth.version,
        };
        let next_version = check_update(&stored, &mint, &args)?;

        depth.mint = ctx.accounts.mint.key();
        depth.updated_slot = args.updated_slot;
        depth.updated_unix = args.updated_unix;
        depth.spot_price_micro_usd = args.spot_price_micro_usd;
        depth.haircut_bps = args.haircut_bps;
        depth.max_clean_exit_usd = args.max_clean_exit_usd;
        depth.confidence = args.confidence;
        depth.flags = args.flags;
        depth.version = next_version;
        depth.bump = ctx.bumps.token_depth;

        emit!(DepthUpdated {
            mint: depth.mint,
            updated_slot: depth.updated_slot,
            updated_unix: depth.updated_unix,
            version: depth.version,
            confidence: depth.confidence,
        });
        Ok(())
    }
}

/// The stored record an update is checked against. A default mint means a new account.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stored {
    pub mint: Pubkey,
    pub updated_slot: u64,
    pub updated_unix: i64,
    pub version: u64,
}

/// Every check on an update except the signer and mint owner, which the accounts enforce.
/// Returns the version to store.
pub fn check_update(
    stored: &Stored,
    mint: &Pubkey,
    args: &UpsertDepthArgs,
) -> core::result::Result<u64, RegistryError> {
    if args.spot_price_micro_usd == 0 {
        return Err(RegistryError::InvalidSpotPrice);
    }
    if args.confidence > 100 {
        return Err(RegistryError::InvalidConfidence);
    }
    if args.haircut_bps.iter().any(|value| *value > 10_000) {
        return Err(RegistryError::InvalidHaircut);
    }
    if args.haircut_bps.windows(2).any(|pair| pair[1] < pair[0]) {
        return Err(RegistryError::DecreasingHaircut);
    }
    if args.updated_unix <= 0 {
        return Err(RegistryError::InvalidTimestamp);
    }
    if stored.mint != Pubkey::default() {
        if stored.mint != *mint {
            return Err(RegistryError::MintMismatch);
        }
        if args.updated_slot < stored.updated_slot {
            return Err(RegistryError::OlderSlot);
        }
        if args.updated_unix < stored.updated_unix {
            return Err(RegistryError::OlderTimestamp);
        }
    }
    stored
        .version
        .checked_add(1)
        .ok_or(RegistryError::VersionOverflow)
}

#[derive(Accounts)]
pub struct InitializeConfig<'info> {
    #[account(init, payer = authority, space = 8 + Config::INIT_SPACE, seeds = [CONFIG_SEED], bump)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SetAuthority<'info> {
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump, has_one = authority @ RegistryError::Unauthorized)]
    pub config: Account<'info, Config>,
    pub authority: Signer<'info>,
}

#[derive(Accounts)]
pub struct UpsertDepth<'info> {
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump, has_one = authority @ RegistryError::Unauthorized)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub authority: Signer<'info>,
    #[account(init_if_needed, payer = authority, space = 8 + TokenDepth::INIT_SPACE, seeds = [DEPTH_SEED, mint.key().as_ref()], bump)]
    pub token_depth: Account<'info, TokenDepth>,
    /// CHECK: with strict-mint the handler requires an SPL token program owner. Without it
    /// (devnet) only the address is used, to mirror mainnet mints. The PDA is always derived
    /// from this address.
    pub mint: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

impl<'info> UpsertDepth<'info> {
    pub fn validate_mint_owner(&self) -> Result<()> {
        require!(
            mint_owner_allowed(self.mint.owner),
            RegistryError::InvalidMintOwner
        );
        Ok(())
    }
}

/// True when strict-mint is off, or when the owner is SPL Token or Token 2022.
pub fn mint_owner_allowed(owner: &Pubkey) -> bool {
    !STRICT_MINT || *owner == token::ID || *owner == token_2022::ID
}

/// Whether this build enforces the mint owner check.
pub const STRICT_MINT: bool = cfg!(feature = "strict-mint");

#[account]
#[derive(InitSpace)]
pub struct Config {
    pub authority: Pubkey,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct TokenDepth {
    pub mint: Pubkey,
    pub updated_slot: u64,
    pub updated_unix: i64,
    pub spot_price_micro_usd: u64,
    pub haircut_bps: [u16; 4],
    pub max_clean_exit_usd: u64,
    pub confidence: u8,
    pub flags: u16,
    pub version: u64,
    pub bump: u8,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, Debug, InitSpace)]
pub struct UpsertDepthArgs {
    pub updated_slot: u64,
    pub updated_unix: i64,
    pub spot_price_micro_usd: u64,
    pub haircut_bps: [u16; 4],
    pub max_clean_exit_usd: u64,
    pub confidence: u8,
    pub flags: u16,
}

#[event]
pub struct DepthUpdated {
    pub mint: Pubkey,
    pub updated_slot: u64,
    pub updated_unix: i64,
    pub version: u64,
    pub confidence: u8,
}

#[error_code]
pub enum RegistryError {
    #[msg("Only the configured authority may update depth")]
    Unauthorized,
    #[msg("The new authority must be a non default public key")]
    InvalidAuthority,
    #[msg("The mint account must be owned by the SPL token program")]
    InvalidMintOwner,
    #[msg("The supplied mint does not match the stored depth account")]
    MintMismatch,
    #[msg("Confidence must be between zero and one hundred")]
    InvalidConfidence,
    #[msg("Haircut basis points cannot exceed one hundred percent")]
    InvalidHaircut,
    #[msg("Haircut cannot decrease as the sale size grows")]
    DecreasingHaircut,
    #[msg("Spot price must be above zero")]
    InvalidSpotPrice,
    #[msg("An older slot cannot replace newer depth")]
    OlderSlot,
    #[msg("Depth version overflowed")]
    VersionOverflow,
    // New variants go last so existing error codes keep their numbers.
    #[msg("An older timestamp cannot replace newer depth")]
    OlderTimestamp,
    #[msg("The update timestamp must be after the Unix epoch")]
    InvalidTimestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args() -> UpsertDepthArgs {
        UpsertDepthArgs {
            updated_slot: 100,
            updated_unix: 1_800_000_000,
            spot_price_micro_usd: 1_000_000,
            haircut_bps: [10, 50, 200, 900],
            max_clean_exit_usd: 25_000,
            confidence: 80,
            flags: 0,
        }
    }

    #[test]
    fn updates_are_checked_against_the_stored_record() {
        let mint = Pubkey::new_unique();
        assert!(matches!(
            check_update(&Stored::default(), &mint, &args()),
            Ok(1)
        ));
        let stored = Stored {
            mint,
            updated_slot: 100,
            updated_unix: 1_800_000_000,
            version: 7,
        };
        assert!(matches!(check_update(&stored, &mint, &args()), Ok(8)));
        assert!(matches!(
            check_update(&stored, &Pubkey::new_unique(), &args()),
            Err(RegistryError::MintMismatch)
        ));
        assert!(matches!(
            check_update(
                &stored,
                &mint,
                &UpsertDepthArgs {
                    updated_slot: 99,
                    ..args()
                }
            ),
            Err(RegistryError::OlderSlot)
        ));
        assert!(matches!(
            check_update(
                &stored,
                &mint,
                &UpsertDepthArgs {
                    updated_unix: 1_799_999_999,
                    ..args()
                }
            ),
            Err(RegistryError::OlderTimestamp)
        ));
        assert!(matches!(
            check_update(
                &stored,
                &mint,
                &UpsertDepthArgs {
                    updated_unix: 0,
                    ..args()
                }
            ),
            Err(RegistryError::InvalidTimestamp)
        ));
        assert!(matches!(
            check_update(
                &Stored {
                    version: u64::MAX,
                    ..stored
                },
                &mint,
                &args()
            ),
            Err(RegistryError::VersionOverflow)
        ));
        // Zero and the largest depth are both valid records.
        assert!(matches!(
            check_update(
                &stored,
                &mint,
                &UpsertDepthArgs {
                    max_clean_exit_usd: 0,
                    ..args()
                }
            ),
            Ok(8)
        ));
        assert!(matches!(
            check_update(
                &stored,
                &mint,
                &UpsertDepthArgs {
                    max_clean_exit_usd: u64::MAX,
                    ..args()
                }
            ),
            Ok(8)
        ));
    }

    #[test]
    fn token_programs_are_always_allowed() {
        assert!(mint_owner_allowed(&token::ID));
        assert!(mint_owner_allowed(&token_2022::ID));
    }

    #[cfg(feature = "strict-mint")]
    #[test]
    fn strict_mint_rejects_other_owners() {
        assert!(!mint_owner_allowed(&anchor_lang::system_program::ID));
        assert!(!mint_owner_allowed(&Pubkey::new_unique()));
    }

    #[cfg(not(feature = "strict-mint"))]
    #[test]
    fn relaxed_mint_accepts_mirrored_mainnet_addresses() {
        assert!(mint_owner_allowed(&anchor_lang::system_program::ID));
        assert!(mint_owner_allowed(&Pubkey::new_unique()));
    }
}
