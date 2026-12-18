//! Which pools give a token a cash exit.
//!
//! A pool only counts as exit depth when selling the token there pays out SOL or a dollar
//! stablecoin. Pools that pair the token with another small token (for example a launch curve
//! quoted in it) hold reserves in USD terms, but selling into them buys that other token.

/// Wrapped SOL, USDC and USDT: the assets a seller actually exits into.
pub const EXIT_ASSETS: [&str; 3] = [
    "So11111111111111111111111111111111111111112",
    "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
    "Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB",
];

/// Decimals of an exit asset: 9 for wrapped SOL, 6 for USDC and USDT.
pub fn exit_asset_decimals(mint: &str) -> Option<u8> {
    match EXIT_ASSETS.iter().position(|asset| *asset == mint)? {
        0 => Some(9),
        _ => Some(6),
    }
}

/// True when the pool trades `token` against SOL, USDC or USDT, on either side.
pub fn is_exit_pool(token: &str, base: &str, quote: &str) -> bool {
    (base == token && EXIT_ASSETS.contains(&quote))
        || (quote == token && EXIT_ASSETS.contains(&base))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "38M2z4UCfZEkUHFzD48vhKQhFhNyRGto8pZbLjNipump";
    const OTHER: &str = "APEDtokenMintPlaceholder1111111111111111111";

    #[test]
    fn only_sol_and_dollar_pairs_count() {
        assert!(is_exit_pool(TOKEN, TOKEN, EXIT_ASSETS[0]));
        assert!(is_exit_pool(TOKEN, EXIT_ASSETS[1], TOKEN));
        // A launch curve quoted in the token pays out the other token.
        assert!(!is_exit_pool(TOKEN, OTHER, TOKEN));
        assert!(!is_exit_pool(TOKEN, TOKEN, OTHER));
    }

    #[test]
    fn exit_assets_know_their_decimals() {
        assert_eq!(exit_asset_decimals(EXIT_ASSETS[0]), Some(9));
        assert_eq!(exit_asset_decimals(EXIT_ASSETS[1]), Some(6));
        assert_eq!(exit_asset_decimals(EXIT_ASSETS[2]), Some(6));
        assert_eq!(exit_asset_decimals(TOKEN), None);
    }
}
