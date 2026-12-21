//! Weather feature extraction with explicit missing-coverage tracking (never silent `0.0`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeatherFeatureSummary {
    pub observation_count: usize,
    pub coverage_pct: f64,
    pub rain_7d_sum: Option<f64>,
}

pub fn summarize_weather(rain_mm_samples: &[f64], expected_days: usize) -> WeatherFeatureSummary {
    if rain_mm_samples.is_empty() || expected_days == 0 {
        return WeatherFeatureSummary {
            observation_count: 0,
            coverage_pct: 0.0,
            rain_7d_sum: None,
        };
    }
    let valid: Vec<f64> = rain_mm_samples
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if valid.is_empty() {
        return WeatherFeatureSummary {
            observation_count: 0,
            coverage_pct: 0.0,
            rain_7d_sum: None,
        };
    }
    let window = valid.len().min(7);
    let rain_7d_sum = valid.iter().rev().take(window).sum();
    let coverage_pct = ((valid.len() as f64) / (expected_days as f64) * 100.0).clamp(0.0, 100.0);
    WeatherFeatureSummary {
        observation_count: valid.len(),
        coverage_pct,
        rain_7d_sum: Some(rain_7d_sum),
    }
}
