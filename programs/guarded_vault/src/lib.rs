#![allow(unexpected_cfgs)]
//! guarded_vault: a vault that refuses any deposit whose paper value is larger than the
//! market can take back cleanly, as recorded by depth_registry.
//!
//! The vault keeps a ledger of positions. It does not take custody of tokens: on devnet the
//! registry mirrors mainnet mints that do not exist there, so no transfer is possible. A
//! mainnet version would add the SPL transfer to `deposit` after the same guard.

use anchor_lang::prelude::*;
use depth_registry::TokenDepth;

declare_id!("8fsdWKy1xWfNoyhQdTeqevhWPiHM4dHq9BrF1JZXpdo7");

const VAULT_SEED: &[u8] = b"vault";
const POSITION_SEED: &[u8] = b"position";
const DEPTH_SEED: &[u8] = b"depth";
const TOKEN_PROGRAM: Pubkey = pubkey!("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA");
const TOKEN_2022_PROGRAM: Pubkey = pubkey!("TokenzQdBNbLqP5VEhdkAS6EPFLC5PQr2Bkb5mwFxLW");
const MINT_DECIMALS_OFFSET: usize = 44;
const MINT_LEN: usize = 82;

#[program]
pub mod guarded_vault {
    use super::*;

    pub fn initialize_vault(ctx: Context<InitializeVault>, max_depth_age_secs: i64) -> Result<()> {
        require!(max_depth_age_secs > 0, VaultError::InvalidMaxAge);
        let vault = &mut ctx.accounts.vault;
        vault.mint = ctx.accounts.mint.key();
        vault.authority = ctx.accounts.authority.key();
        vault.max_depth_age_secs = max_depth_age_secs;
        vault.total_deposited = 0;
        vault.bump = ctx.bumps.vault;
        Ok(())
    }

    pub fn deposit(ctx: Context<Deposit>, amount: u64, decimals: u8) -> Result<()> {
        require!(amount > 0, VaultError::ZeroAmount);
        check_decimals(&ctx.accounts.mint, decimals)?;
        let depth = TokenDepth::try_deserialize(&mut &ctx.accounts.depth.try_borrow_data()?[..])
            .map_err(|_| error!(VaultError::InvalidDepthAccount))?;
        require_keys_eq!(
            depth.mint,
            ctx.accounts.vault.mint,
            VaultError::MintMismatch
        );
        let now = Clock::get()?.unix_timestamp;
        require!(
            now.saturating_sub(depth.updated_unix) <= ctx.accounts.vault.max_depth_age_secs,
            VaultError::StaleDepth
        );
        let paper_micro_usd = paper_value_micro_usd(amount, decimals, depth.spot_price_micro_usd)?;
        let clean_micro_usd = u128::from(depth.max_clean_exit_usd) * 1_000_000;
        require!(
            paper_micro_usd <= clean_micro_usd,
            VaultError::DepositTooLarge
        );

        let position = &mut ctx.accounts.position;
        position.vault = ctx.accounts.vault.key();
        position.owner = ctx.accounts.depositor.key();
        position.amount = position
            .amount
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;
        position.bump = ctx.bumps.position;
        let vault = &mut ctx.accounts.vault;
        vault.total_deposited = vault
            .total_deposited
            .checked_add(amount)
            .ok_or(VaultError::Overflow)?;

        emit!(DepositAccepted {
            vault: vault.key(),
            owner: position.owner,
            amount,
            paper_value_micro_usd: u64::try_from(paper_micro_usd)
                .map_err(|_| VaultError::Overflow)?,
            max_clean_exit_usd: depth.max_clean_exit_usd,
            depth_updated_slot: depth.updated_slot,
        });
        Ok(())
    }
}

/// Paper value in micro USD: raw amount times micro USD price, scaled down by the decimals.
pub fn paper_value_micro_usd(amount: u64, decimals: u8, spot_price_micro_usd: u64) -> Result<u128> {
    let scale = 10_u128
        .checked_pow(u32::from(decimals))
        .ok_or(VaultError::Overflow)?;
    u128::from(amount)
        .checked_mul(u128::from(spot_price_micro_usd))
        .map(|value| value / scale)
        .ok_or_else(|| error!(VaultError::Overflow))
}

/// When the mint exists on this cluster the caller's decimals must match it. On devnet the
/// registry mirrors mainnet mints that are absent, so a missing mint account is allowed.
fn check_decimals(mint: &UncheckedAccount, decimals: u8) -> Result<()> {
    let owner = *mint.owner;
    if owner != TOKEN_PROGRAM && owner != TOKEN_2022_PROGRAM {
        require!(mint.data_is_empty(), VaultError::InvalidMint);
        return Ok(());
    }
    let data = mint.try_borrow_data()?;
    require!(data.len() >= MINT_LEN, VaultError::InvalidMint);
    require!(
        data[MINT_DECIMALS_OFFSET] == decimals,
        VaultError::DecimalsMismatch
    );
    Ok(())
}

#[derive(Accounts)]
pub struct InitializeVault<'info> {
    #[account(init, payer = authority, space = 8 + Vault::INIT_SPACE, seeds = [VAULT_SEED, mint.key().as_ref()], bump)]
    pub vault: Account<'info, Vault>,
    /// CHECK: only the address is stored; deposits check the mint again.
    pub mint: UncheckedAccount<'info>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(mut, seeds = [VAULT_SEED, mint.key().as_ref()], bump = vault.bump, has_one = mint @ VaultError::MintMismatch)]
    pub vault: Account<'info, Vault>,
    /// CHECK: checked against the vault and, when present on this cluster, for decimals.
    pub mint: UncheckedAccount<'info>,
    /// CHECK: must be the depth_registry PDA for this mint, owned by depth_registry; decoded
    /// with the registry's own account type, which checks the discriminator.
    #[account(seeds = [DEPTH_SEED, mint.key().as_ref()], bump, seeds::program = depth_registry::ID, owner = depth_registry::ID @ VaultError::InvalidDepthAccount)]
    pub depth: UncheckedAccount<'info>,
    #[account(init_if_needed, payer = depositor, space = 8 + Position::INIT_SPACE, seeds = [POSITION_SEED, vault.key().as_ref(), depositor.key().as_ref()], bump)]
    pub position: Account<'info, Position>,
    #[account(mut)]
    pub depositor: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[account]
#[derive(InitSpace)]
pub struct Vault {
    pub mint: Pubkey,
    pub authority: Pubkey,
    pub max_depth_age_secs: i64,
    pub total_deposited: u64,
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Position {
    pub vault: Pubkey,
    pub owner: Pubkey,
    pub amount: u64,
    pub bump: u8,
}

#[event]
pub struct DepositAccepted {
    pub vault: Pubkey,
    pub owner: Pubkey,
    pub amount: u64,
    pub paper_value_micro_usd: u64,
    pub max_clean_exit_usd: u64,
    pub depth_updated_slot: u64,
}

#[error_code]
pub enum VaultError {
    #[msg("The deposit is worth more than the market can take back cleanly")]
    DepositTooLarge,
    #[msg("The depth account is older than this vault accepts")]
    StaleDepth,
    #[msg("The depth account is not a depth_registry account for this mint")]
    InvalidDepthAccount,
    #[msg("The mint does not match the vault")]
    MintMismatch,
    #[msg("The decimals do not match the mint account")]
    DecimalsMismatch,
    #[msg("The mint account is not a token mint")]
    InvalidMint,
    #[msg("Deposit amount must be above zero")]
    ZeroAmount,
    #[msg("Maximum depth age must be above zero")]
    InvalidMaxAge,
    #[msg("Arithmetic overflow")]
    Overflow,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_value_scales_by_decimals() {
        // 400 tokens with 6 decimals at 1 dollar.
        assert_eq!(
            paper_value_micro_usd(400_000_000, 6, 1_000_000).ok(),
            Some(400_000_000)
        );
        // 1,000,000 VINE at 0.006823 dollars is 6,823 dollars.
        assert_eq!(
            paper_value_micro_usd(1_000_000_000_000, 6, 6_823).ok(),
            Some(6_823_000_000)
        );
        assert_eq!(
            paper_value_micro_usd(u64::MAX, 0, u64::MAX).ok(),
            Some(u128::from(u64::MAX) * u128::from(u64::MAX))
        );
        assert!(paper_value_micro_usd(1, 40, 1).is_err());
    }
}
