//! The scheduled accuracy check: engine estimates against real Jupiter quotes.

/// Sale sizes sampled for every token, in US dollars.
pub const SAMPLE_SIZES_USD: [f64; 5] = [100.0, 1_000.0, 5_000.0, 25_000.0, 100_000.0];

/// The scoreboard label for a sample size.
pub fn size_bucket(size_usd: f64) -> &'static str {
    match size_usd.round() as u64 {
        100 => "$100",
        1_000 => "$1,000",
        5_000 => "$5,000",
        10_000 => "$10,000",
        25_000 => "$25,000",
        100_000 => "$100,000",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_size_has_its_own_bucket() {
        let labels: Vec<_> = SAMPLE_SIZES_USD
            .iter()
            .map(|size| size_bucket(*size))
            .collect();
        assert_eq!(labels, ["$100", "$1,000", "$5,000", "$25,000", "$100,000"]);
        assert_eq!(size_bucket(10_000.0), "$10,000");
        assert_eq!(size_bucket(42.0), "other");
    }
}
