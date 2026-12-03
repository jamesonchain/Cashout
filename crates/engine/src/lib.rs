//! Pure exit estimation primitives. Stage 2 adds routing and calibrated curves.
pub fn paper_value(size_usd: f64) -> f64 {
    size_usd.max(0.0)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paper_value_is_non_negative() {
        assert_eq!(paper_value(-1.0), 0.0);
    }
}
