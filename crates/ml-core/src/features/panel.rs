//! Versioned feature panel builder preserving weather/calendar coverage metadata (no `let _panel`).

use crate::domain::dataset::PriceSeries;
use crate::domain::features::FeaturePanelMetadata;

use super::calendar::days_to_next_idulfitri;
use super::lags::lag_return;
use super::weather::{WeatherFeatureSummary, summarize_weather};

#[derive(Debug, Clone, PartialEq)]
pub struct BuiltFeatureRow {
    pub commodity_code: String,
    pub regency_code: String,
    pub lag_7_return: Option<f64>,
    pub rain_7d_sum: Option<f64>,
    pub days_to_idulfitri: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BuiltFeaturePanel {
    pub metadata: FeaturePanelMetadata,
    pub rows: Vec<BuiltFeatureRow>,
}

pub fn build_panel(
    cycle_id: &str,
    series: &[PriceSeries],
    weather_samples: &[f64],
) -> BuiltFeaturePanel {
    let weather: WeatherFeatureSummary = summarize_weather(weather_samples, series.len().max(1));
    let mut rows = Vec::with_capacity(series.len());
    let mut calendar_days_present = 0u64;

    for s in series {
        let days_to_eid = s.dates.last().copied().map(days_to_next_idulfitri);
        if days_to_eid.is_some() {
            calendar_days_present += 1;
        }
        rows.push(BuiltFeatureRow {
            commodity_code: s.commodity_code.clone(),
            regency_code: s.regency_code.clone(),
            lag_7_return: lag_return(&s.values, 7),
            rain_7d_sum: weather.rain_7d_sum,
            days_to_idulfitri: days_to_eid,
        });
    }

    if weather.observation_count == 0 {
        tracing::warn!(cycle_id = %cycle_id, "feature panel dibangun tanpa observasi cuaca (coverage 0%)");
    }

    BuiltFeaturePanel {
        metadata: FeaturePanelMetadata {
            cycle_id: cycle_id.to_string(),
            row_count: rows.len() as u64,
            has_weather: weather.observation_count > 0,
            weather_coverage_pct: weather.coverage_pct,
            calendar_days_present,
            artifact_uri: None,
        },
        rows,
    }
}
