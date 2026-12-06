use anchor_lang::prelude::*;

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

    pub fn upsert_depth(ctx: Context<UpsertDepth>, args: UpsertDepthArgs) -> Result<()> {
        require!(args.confidence <= 100, RegistryError::InvalidConfidence);
        require!(
            args.haircut_bps.iter().all(|value| *value <= 10_000),
            RegistryError::InvalidHaircut
        );
        let depth = &mut ctx.accounts.token_depth;
        depth.mint = ctx.accounts.mint.key();
        depth.updated_slot = args.updated_slot;
        depth.updated_unix = args.updated_unix;
        depth.spot_price_micro_usd = args.spot_price_micro_usd;
        depth.haircut_bps = args.haircut_bps;
        depth.max_clean_exit_usd = args.max_clean_exit_usd;
        depth.confidence = args.confidence;
        depth.flags = args.flags;
        depth.version = depth.version.saturating_add(1);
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

#[derive(Accounts)]
pub struct InitializeConfig<'info> {
    #[account(init, payer = authority, space = 8 + Config::INIT_SPACE, seeds = [CONFIG_SEED], bump)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct UpsertDepth<'info> {
    #[account(mut, seeds = [CONFIG_SEED], bump = config.bump, has_one = authority @ RegistryError::Unauthorized)]
    pub config: Account<'info, Config>,
    #[account(mut)]
    pub authority: Signer<'info>,
    #[account(init_if_needed, payer = authority, space = 8 + TokenDepth::INIT_SPACE, seeds = [DEPTH_SEED, mint.key().as_ref()], bump)]
    pub token_depth: Account<'info, TokenDepth>,
    /// CHECK: The registry stores the mint public key and does not read account data.
    pub mint: UncheckedAccount<'info>,
    pub system_program: Program<'info, System>,
}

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
    pub flags: u64,
    pub version: u64,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, Copy, InitSpace)]
pub struct UpsertDepthArgs {
    pub updated_slot: u64,
    pub updated_unix: i64,
    pub spot_price_micro_usd: u64,
    pub haircut_bps: [u16; 4],
    pub max_clean_exit_usd: u64,
    pub confidence: u8,
    pub flags: u64,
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
    #[msg("Confidence must be between zero and one hundred")]
    InvalidConfidence,
    #[msg("Haircut basis points cannot exceed one hundred percent")]
    InvalidHaircut,
}
