//! Versioned feature panel store metadata per `cycle_id` (`#24`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeaturePanelRef {
    pub cycle_id: String,
    pub artifact_uri: String,
    pub row_count: u64,
    pub has_weather: bool,
    pub weather_coverage_pct: f64,
}

impl FeaturePanelRef {
    pub fn new(
        cycle_id: impl Into<String>,
        artifact_uri: impl Into<String>,
        row_count: u64,
        weather_coverage_pct: f64,
    ) -> Self {
        let cov = weather_coverage_pct.clamp(0.0, 100.0);
        Self {
            cycle_id: cycle_id.into(),
            artifact_uri: artifact_uri.into(),
            row_count,
            has_weather: cov > 0.0,
            weather_coverage_pct: cov,
        }
    }
}
