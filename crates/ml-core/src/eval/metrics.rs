//! Regression evaluation metrics (RMSE & MAPE).

use crate::domain::eval::EvaluationMetrics;
use crate::domain::model::MlCoreError;

pub fn compute_metrics(actual: &[f64], predicted: &[f64]) -> Result<EvaluationMetrics, MlCoreError> {
    if actual.len() != predicted.len() || actual.is_empty() {
        return Err(MlCoreError::Validation(
            "actual dan predicted harus sama panjang dan tidak kosong".into(),
        ));
    }
    let mut sq_err = 0.0;
    let mut ape_sum = 0.0;
    let mut ape_n = 0usize;
    for (&a, &p) in actual.iter().zip(predicted.iter()) {
        if !a.is_finite() || !p.is_finite() {
            return Err(MlCoreError::Validation("nilai metrik harus finite".into()));
        }
        let err = a - p;
        sq_err += err * err;
        if a.abs() > 1e-9 {
            ape_sum += (err.abs() / a.abs()) * 100.0;
            ape_n += 1;
        }
    }
    let rmse = (sq_err / (actual.len() as f64)).sqrt();
    let mape = if ape_n > 0 {
        ape_sum / (ape_n as f64)
    } else {
        0.0
    };
    Ok(EvaluationMetrics {
        mape,
        rmse,
        sample_count: actual.len(),
    })
}
