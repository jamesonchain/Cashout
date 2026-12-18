//! Accuracy broken down by venue, pool type and size, to find where the error comes from.

use crate::stats::{Metric, median_signed, metric};
use serde::Serialize;
use std::collections::BTreeMap;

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

/// The main pool DEX when the sample recorded a usable one.
fn recorded(main_pool_dex: Option<&str>) -> Option<&str> {
    main_pool_dex.filter(|dex| !dex.is_empty() && *dex != "unknown")
}

/// Where a sample's estimate came from: the main pool's DEX when the sample recorded it,
/// otherwise Jupiter's route label for older samples.
pub fn venue(main_pool_dex: Option<&str>, route_label: &str) -> (String, PoolType) {
    match recorded(main_pool_dex) {
        Some(dex) => (dex.to_owned(), pool_type_for_dex_id(dex)),
        None => (
            route_label.to_owned(),
            pool_type_for_route_label(route_label),
        ),
    }
}

/// One accepted sample, as stored.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Row {
    pub size_bucket: String,
    pub dex: String,
    pub main_pool_dex: Option<String>,
    pub error_bps: i32,
    /// (estimate - quote) / quote in basis points: positive when the engine promised too much.
    pub signed_error_bps: f64,
    /// The previous model's error on the same quote, for samples that recorded it.
    pub baseline_error_bps: Option<i32>,
}

/// The current model against the previous one, on samples scored by both.
#[derive(Serialize)]
pub struct Comparison {
    pub samples: usize,
    pub current: Metric,
    pub baseline: Metric,
    pub by_size_bucket: BTreeMap<String, ComparedMetric>,
}

#[derive(Serialize)]
pub struct ComparedMetric {
    pub current: Metric,
    pub baseline: Metric,
}

/// Compares the two models where a sample holds both errors; None when none does.
pub fn comparison(rows: &[Row]) -> Option<Comparison> {
    let mut current = Vec::new();
    let mut baseline = Vec::new();
    let mut by_size: BTreeMap<String, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
    for row in rows {
        let Some(old) = row.baseline_error_bps else {
            continue;
        };
        current.push(f64::from(row.error_bps));
        baseline.push(f64::from(old));
        let bucket = by_size.entry(row.size_bucket.clone()).or_default();
        bucket.0.push(f64::from(row.error_bps));
        bucket.1.push(f64::from(old));
    }
    (!current.is_empty()).then(|| Comparison {
        samples: current.len(),
        current: metric(&current),
        baseline: metric(&baseline),
        by_size_bucket: by_size
            .into_iter()
            .map(|(size, (new, old))| {
                (
                    size,
                    ComparedMetric {
                        current: metric(&new),
                        baseline: metric(&old),
                    },
                )
            })
            .collect(),
    })
}

#[derive(Serialize)]
pub struct Breakdown {
    pub samples: usize,
    /// Samples whose venue is the recorded main pool, against Jupiter's route for older ones.
    pub samples_with_main_pool: usize,
    pub overall: Metric,
    pub by_dex: BTreeMap<String, Metric>,
    pub by_pool_type: BTreeMap<PoolType, Metric>,
    pub by_size_bucket: BTreeMap<String, Metric>,
    pub by_pool_type_and_size: BTreeMap<PoolType, BTreeMap<String, Metric>>,
    /// Median signed error per pool type and size: the direction the engine is off.
    pub bias_by_pool_type_and_size: BTreeMap<PoolType, BTreeMap<String, f64>>,
    /// The current model against the previous one on the same quotes, once samples hold both.
    pub model_comparison: Option<Comparison>,
}

fn summarize<K: Ord>(groups: BTreeMap<K, Vec<f64>>) -> BTreeMap<K, Metric> {
    groups
        .into_iter()
        .map(|(key, values)| (key, metric(&values)))
        .collect()
}

/// Median and p90 absolute error for every group.
pub fn breakdown(rows: &[Row]) -> Breakdown {
    let mut all = Vec::with_capacity(rows.len());
    let mut by_dex: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut by_type: BTreeMap<PoolType, Vec<f64>> = BTreeMap::new();
    let mut by_size: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut by_type_size: BTreeMap<PoolType, BTreeMap<String, Vec<f64>>> = BTreeMap::new();
    let mut signed: BTreeMap<PoolType, BTreeMap<String, Vec<f64>>> = BTreeMap::new();
    let mut with_main_pool = 0;
    for row in rows {
        let error = f64::from(row.error_bps);
        let (dex, pool_type) = venue(row.main_pool_dex.as_deref(), &row.dex);
        if recorded(row.main_pool_dex.as_deref()).is_some() {
            with_main_pool += 1;
        }
        all.push(error);
        by_dex.entry(dex).or_default().push(error);
        by_type.entry(pool_type).or_default().push(error);
        by_size
            .entry(row.size_bucket.clone())
            .or_default()
            .push(error);
        signed
            .entry(pool_type)
            .or_default()
            .entry(row.size_bucket.clone())
            .or_default()
            .push(row.signed_error_bps);
        by_type_size
            .entry(pool_type)
            .or_default()
            .entry(row.size_bucket.clone())
            .or_default()
            .push(error);
    }
    Breakdown {
        samples: rows.len(),
        samples_with_main_pool: with_main_pool,
        overall: metric(&all),
        by_dex: summarize(by_dex),
        by_pool_type: summarize(by_type),
        by_size_bucket: summarize(by_size),
        by_pool_type_and_size: by_type_size
            .into_iter()
            .map(|(pool_type, sizes)| (pool_type, summarize(sizes)))
            .collect(),
        bias_by_pool_type_and_size: signed
            .into_iter()
            .map(|(pool_type, sizes)| {
                let medians = sizes
                    .into_iter()
                    .map(|(size, values)| (size, median_signed(&values)))
                    .collect();
                (pool_type, medians)
            })
            .collect(),
        model_comparison: comparison(rows),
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

    fn row(size: &str, dex: &str, main: Option<&str>, error: i32) -> Row {
        Row {
            size_bucket: size.to_owned(),
            dex: dex.to_owned(),
            main_pool_dex: main.map(str::to_owned),
            error_bps: error,
            signed_error_bps: f64::from(-error),
            baseline_error_bps: None,
        }
    }

    #[test]
    fn comparison_scores_both_models_on_the_same_samples() {
        assert!(comparison(&[row("$100", "Raydium", None, 10)]).is_none());
        let mut rows = vec![
            row("$100", "Raydium", None, 10),
            row("$100,000", "Raydium", None, 200),
            row("$100", "Raydium", None, 7),
        ];
        rows[0].baseline_error_bps = Some(15);
        rows[1].baseline_error_bps = Some(900);
        let result = comparison(&rows).expect("two compared samples");
        assert_eq!(result.samples, 2);
        assert_eq!(result.current.p90_abs_error_bps, 200.0);
        assert_eq!(result.baseline.p90_abs_error_bps, 900.0);
        assert_eq!(
            result.by_size_bucket["$100"].baseline.median_abs_error_bps,
            15.0
        );
    }

    #[test]
    fn breakdown_groups_by_venue_type_and_size() {
        let rows = vec![
            row("$100", "Raydium", Some("orca"), 10),
            row("$100", "Raydium", Some("orca"), 30),
            row("$100,000", "Pump.fun Amm", None, 900),
            row("$100,000", "Raydium", Some("raydium"), 100),
        ];
        let result = breakdown(&rows);
        assert_eq!(result.samples, 4);
        assert_eq!(result.samples_with_main_pool, 3);
        assert_eq!(result.by_dex["orca"].count, 2);
        assert_eq!(result.by_dex["orca"].median_abs_error_bps, 10.0);
        assert_eq!(result.by_dex["orca"].p90_abs_error_bps, 30.0);
        assert_eq!(result.by_pool_type[&PoolType::ConstantProduct].count, 2);
        assert_eq!(result.by_pool_type[&PoolType::Concentrated].count, 2);
        assert_eq!(result.by_size_bucket["$100,000"].p90_abs_error_bps, 900.0);
        assert_eq!(
            result.by_pool_type_and_size[&PoolType::ConstantProduct]["$100,000"].count,
            2
        );
        assert_eq!(
            result.bias_by_pool_type_and_size[&PoolType::ConstantProduct]["$100,000"],
            -900.0
        );
        let json = serde_json::to_value(&result).expect("serializes");
        assert_eq!(json["by_pool_type"]["concentrated"]["count"], 2);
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
