//! Pure carry-forward builder preserving original `last_available_date` and `id_asal`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use serde_json::{Value, json};

use crate::domain::entities::{DataPoint, TimeSeriesSpec};

/// Prior valid non-carried-forward observation eligible for carrying forward.
#[derive(Debug, Clone, PartialEq)]
pub struct CarryForwardCandidate {
    pub origin_id: String,
    pub period: NaiveDate,
    pub value: f64,
    pub validation_status: String,
}

/// Produce `is_carried_forward = true` points for expected series missing from today's fresh observations.
///
/// Series with no historical candidate are returned in the second vector (to record ERROR state).
pub fn build_carry_forward_points(
    expected: &[TimeSeriesSpec],
    covered_keys: &BTreeSet<String>,
    history: &BTreeMap<String, CarryForwardCandidate>,
    crawl_day: NaiveDate,
) -> (Vec<DataPoint>, Vec<TimeSeriesSpec>) {
    let mut carried = Vec::new();
    let mut missing_history = Vec::new();

    for series in expected {
        if covered_keys.contains(&series.series_key) {
            continue;
        }
        if let Some(latest) = history.get(&series.series_key) {
            let mut cf_series = series.clone();
            if !latest.validation_status.is_empty() {
                cf_series.validation_status = latest.validation_status.clone();
            }
            let mut attrs = BTreeMap::new();
            attrs.insert("id_asal".to_string(), Value::String(latest.origin_id.clone()));
            attrs.insert(
                "last_available_date".to_string(),
                json!(latest.period.format("%Y-%m-%d").to_string()),
            );
            carried.push(DataPoint {
                series: cf_series,
                period: crawl_day,
                value: Some(latest.value),
                is_carried_forward: true,
                source_url: series.source_url.clone(),
                attributes: attrs,
            });
        } else {
            missing_history.push(series.clone());
        }
    }

    (carried, missing_history)
}
