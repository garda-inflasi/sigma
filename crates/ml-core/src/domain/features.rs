//! Feature panel schema & coverage metadata contracts.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeaturePanelMetadata {
    pub cycle_id: String,
    pub row_count: u64,
    pub has_weather: bool,
    pub weather_coverage_pct: f64,
    pub calendar_days_present: u64,
    pub artifact_uri: Option<String>,
}
