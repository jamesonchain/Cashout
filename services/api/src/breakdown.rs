//! Accuracy broken down by venue, pool type and size, to find where the error comes from.

use serde::Serialize;

/// How a pool prices a swap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PoolType {
    /// x * y = k over the full price range.
    ConstantProduct,
    /// Liquidity placed in ticks or bins.
    Concentrated,
    /// A launch curve that sells from the program's own reserve.
    BondingCurve,
    Other,
}

/// The pool type for a CoinGecko DEX id. Each mapping was checked against the owner program of
/// live pools listed under that id; ids not checked that way are `Other`.
pub fn pool_type_for_dex_id(dex_id: &str) -> PoolType {
    match dex_id {
        // Whirlpool, Raydium CLMM, Meteora DLMM (LBUZKhRx...), DLMM Pro (dPro1D5w...) and
        // PancakeSwap v3 on Solana.
        "orca" | "raydium-clmm" | "meteora" | "meteora-dlmm-pro" | "pancakeswap-v3-solana" => {
            PoolType::Concentrated
        }
        // Raydium AMM v4 and CPMM, PumpSwap, Meteora DAMM v2 (cp-amm).
        "raydium" | "pumpswap" | "meteora-damm-v2" => PoolType::ConstantProduct,
        // Pump.fun, Meteora dynamic bonding curve, Raydium LaunchLab.
        "pump-fun" | "meteora-dbc" | "raydium-launchlab" => PoolType::BondingCurve,
        _ => PoolType::Other,
    }
}

/// The pool type for a Jupiter route label, used for samples stored before the main pool was
/// recorded. Labels name the same programs as the DEX ids above; unknown labels are `Other`.
pub fn pool_type_for_route_label(label: &str) -> PoolType {
    match label {
        "Whirlpool" | "Raydium CLMM" | "Meteora DLMM" | "Meteora DLMM Pro" => {
            PoolType::Concentrated
        }
        // "Pump.fun Amm" is PumpSwap.
        "Raydium" | "Raydium CP" | "Pump.fun Amm" | "Meteora DAMM v2" => PoolType::ConstantProduct,
        "Pump.fun" => PoolType::BondingCurve,
        _ => PoolType::Other,
    }
}

/// Where a sample's estimate came from: the main pool's DEX when the sample recorded it,
/// otherwise Jupiter's route label for older samples.
pub fn venue(main_pool_dex: Option<&str>, route_label: &str) -> (String, PoolType) {
    match main_pool_dex.filter(|dex| !dex.is_empty() && *dex != "unknown") {
        Some(dex) => (dex.to_owned(), pool_type_for_dex_id(dex)),
        None => (
            route_label.to_owned(),
            pool_type_for_route_label(route_label),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dex_ids_map_to_their_checked_pool_types() {
        assert_eq!(pool_type_for_dex_id("orca"), PoolType::Concentrated);
        assert_eq!(pool_type_for_dex_id("raydium-clmm"), PoolType::Concentrated);
        assert_eq!(pool_type_for_dex_id("meteora"), PoolType::Concentrated);
        assert_eq!(pool_type_for_dex_id("raydium"), PoolType::ConstantProduct);
        assert_eq!(pool_type_for_dex_id("pumpswap"), PoolType::ConstantProduct);
        assert_eq!(
            pool_type_for_dex_id("meteora-damm-v2"),
            PoolType::ConstantProduct
        );
        assert_eq!(pool_type_for_dex_id("pump-fun"), PoolType::BondingCurve);
        assert_eq!(pool_type_for_dex_id("hadron"), PoolType::Other);
    }

    #[test]
    fn route_labels_map_to_the_same_pool_types() {
        assert_eq!(
            pool_type_for_route_label("Whirlpool"),
            PoolType::Concentrated
        );
        assert_eq!(
            pool_type_for_route_label("Meteora DLMM"),
            PoolType::Concentrated
        );
        assert_eq!(
            pool_type_for_route_label("Pump.fun Amm"),
            PoolType::ConstantProduct
        );
        assert_eq!(
            pool_type_for_route_label("Raydium"),
            PoolType::ConstantProduct
        );
        assert_eq!(pool_type_for_route_label("Scorch"), PoolType::Other);
    }

    #[test]
    fn venue_prefers_the_recorded_main_pool() {
        assert_eq!(
            venue(Some("orca"), "Raydium"),
            ("orca".to_owned(), PoolType::Concentrated)
        );
        assert_eq!(
            venue(None, "Raydium"),
            ("Raydium".to_owned(), PoolType::ConstantProduct)
        );
        assert_eq!(
            venue(Some("unknown"), "Whirlpool"),
            ("Whirlpool".to_owned(), PoolType::Concentrated)
        );
    }
}
