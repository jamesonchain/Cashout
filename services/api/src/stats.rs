//! Error percentiles for the accuracy scoreboard.

use serde::Serialize;

#[derive(Serialize)]
pub struct Metric {
    pub count: usize,
    pub median_abs_error_bps: f64,
    pub p90_abs_error_bps: f64,
}
/// Nearest rank percentile on sorted values: the value at rank ceil(p/100 * n). The p90 can
/// never fall below the median, even for two samples.
fn nearest_rank(sorted: &[f64], percent: usize) -> f64 {
    let rank = (sorted.len() * percent).div_ceil(100).max(1);
    sorted[rank.min(sorted.len()) - 1]
}

pub fn metric(values: &[f64]) -> Metric {
    if values.is_empty() {
        return Metric {
            count: 0,
            median_abs_error_bps: 0.0,
            p90_abs_error_bps: 0.0,
        };
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    Metric {
        count: sorted.len(),
        median_abs_error_bps: nearest_rank(&sorted, 50),
        p90_abs_error_bps: nearest_rank(&sorted, 90),
    }
}

/// The median of signed errors: positive when the engine estimate is above the quote.
pub fn median_signed(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    nearest_rank(&sorted, 50)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metric_calculates_percentiles() {
        let result = metric(&[10.0, 20.0, 30.0, 40.0, 50.0]);
        assert_eq!(result.count, 5);
        assert_eq!(result.median_abs_error_bps, 30.0);
        assert_eq!(result.p90_abs_error_bps, 50.0);
        let pair = metric(&[529.0, 561.0]);
        assert_eq!(pair.median_abs_error_bps, 529.0);
        assert_eq!(pair.p90_abs_error_bps, 561.0);
        let ten = metric(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
        assert_eq!(ten.median_abs_error_bps, 5.0);
        assert_eq!(ten.p90_abs_error_bps, 9.0);
    }

    #[test]
    fn median_signed_keeps_the_direction() {
        assert_eq!(median_signed(&[-30.0, 5.0, 40.0]), 5.0);
        assert_eq!(median_signed(&[-30.0, -10.0, 40.0]), -10.0);
        assert_eq!(median_signed(&[]), 0.0);
    }
}
