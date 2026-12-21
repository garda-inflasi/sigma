//! Simple exponential smoothing / Holt-Winters level forecaster.

use crate::domain::model::MlCoreError;
use crate::domain::ports::QuantileForecaster;

#[derive(Debug, Clone, Copy)]
pub struct HoltWintersForecaster {
    pub alpha: f64,
}

impl Default for HoltWintersForecaster {
    fn default() -> Self {
        Self { alpha: 0.35 }
    }
}

impl QuantileForecaster for HoltWintersForecaster {
    fn model_key(&self) -> &'static str {
        "holt_winters"
    }

    fn forecast_quantiles(&self, y: &[f64], horizons: &[u32]) -> Result<Vec<[f64; 3]>, MlCoreError> {
        let first = y
            .first()
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .ok_or_else(|| MlCoreError::Validation("deret harga kosong".into()))?;
        let alpha = self.alpha.clamp(0.05, 0.95);
        let mut level = first;
        for &v in y.iter().skip(1) {
            if v.is_finite() && v > 0.0 {
                level = alpha * v + (1.0 - alpha) * level;
            }
        }
        Ok(horizons
            .iter()
            .map(|&h| {
                let spread = level * 0.015 * (f64::from(h) / 7.0).sqrt();
                [(level - spread).max(1.0), level, level + spread]
            })
            .collect())
    }
}
