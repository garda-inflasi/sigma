//! Incremental update & drift check contract (`#[cfg(feature = "incremental")]`).

pub const FEATURE_NAME: &str = "incremental";

pub fn needs_incremental_update(drift_score: f64, threshold: f64) -> bool {
    drift_score.is_finite() && drift_score >= threshold
}
