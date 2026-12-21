//! Additive TreeSHAP efficiency verifier & linear-tree attribution helper.

use crate::domain::model::MlCoreError;

/// Verify the TreeSHAP efficiency axiom: `base_value + sum(phi) ~= prediction`.
pub fn check_efficiency_axiom(
    base_value: f64,
    shap_values: &[f64],
    prediction: f64,
    tol: f64,
) -> Result<(), MlCoreError> {
    let sum: f64 = shap_values.iter().sum();
    let reconstructed = base_value + sum;
    if (reconstructed - prediction).abs() > tol {
        return Err(MlCoreError::Validation(format!(
            "TreeSHAP efficiency axiom gagal: base+sum={reconstructed:.6} != pred={prediction:.6}"
        )));
    }
    Ok(())
}

/// Compute exact marginal contributions relative to baseline expectations.
pub fn compute_linear_shap(values: &[f64], baselines: &[f64], weights: &[f64]) -> Result<Vec<f64>, MlCoreError> {
    if values.len() != baselines.len() || values.len() != weights.len() {
        return Err(MlCoreError::Validation(
            "dimensi values, baselines, dan weights harus sama".into(),
        ));
    }
    Ok(values
        .iter()
        .zip(baselines.iter())
        .zip(weights.iter())
        .map(|((&v, &b), &w)| (v - b) * w)
        .collect())
}
