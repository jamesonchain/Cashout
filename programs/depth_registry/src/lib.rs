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
        validate_args(&args)?;
        let depth = &mut ctx.accounts.token_depth;

        // init_if_needed only creates an absent PDA. Existing state is never reset;
        // all updates below preserve the stored mint and advance the version safely.
        if depth.mint != Pubkey::default() {
            require_keys_eq!(
                depth.mint,
                ctx.accounts.mint.key(),
                RegistryError::MintMismatch
            );
            require!(
                args.updated_slot >= depth.updated_slot,
                RegistryError::OlderSlot
            );
        }

        depth.mint = ctx.accounts.mint.key();
        depth.updated_slot = args.updated_slot;
        depth.updated_unix = args.updated_unix;
        depth.spot_price_micro_usd = args.spot_price_micro_usd;
        depth.haircut_bps = args.haircut_bps;
        depth.max_clean_exit_usd = args.max_clean_exit_usd;
        depth.confidence = args.confidence;
        depth.flags = args.flags;
        depth.version = depth
            .version
            .checked_add(1)
            .ok_or(RegistryError::VersionOverflow)?;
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

fn validate_args(args: &UpsertDepthArgs) -> Result<()> {
    require!(
        args.spot_price_micro_usd > 0,
        RegistryError::InvalidSpotPrice
    );
    require!(args.confidence <= 100, RegistryError::InvalidConfidence);
    require!(
        args.haircut_bps.iter().all(|value| *value <= 10_000),
        RegistryError::InvalidHaircut
    );
    require!(
        args.haircut_bps.windows(2).all(|pair| pair[1] >= pair[0]),
        RegistryError::DecreasingHaircut
    );
    Ok(())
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

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
