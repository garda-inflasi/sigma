//! Naive persistence quantile forecaster baseline.

use crate::domain::model::MlCoreError;
use crate::domain::ports::QuantileForecaster;

#[derive(Debug, Default, Clone, Copy)]
pub struct NaiveForecaster;

impl QuantileForecaster for NaiveForecaster {
    fn model_key(&self) -> &'static str {
        "naive"
    }

    fn forecast_quantiles(&self, y: &[f64], horizons: &[u32]) -> Result<Vec<[f64; 3]>, MlCoreError> {
        let last = y
            .last()
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| MlCoreError::Validation("deret harga kosong atau tidak valid".into()))?;
        Ok(horizons
            .iter()
            .map(|&h| {
                let spread = last * 0.02 * (f64::from(h) / 7.0).sqrt();
                [(last - spread).max(1.0), last, last + spread]
            })
            .collect())
    }
}
