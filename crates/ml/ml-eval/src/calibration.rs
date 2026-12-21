//! Out-of-time calibration, eligibility gates, and pressure-score mapping.
//!
//! Mirrors `apps/ml/src/garda_ml/evaluation/calibration.py`.

use ml_domain::constants::{MIN_ROC_AUC_ELIGIBLE, PRESSURE_THRESHOLD, SURPLUS_THRESHOLD};

/// Map calibrated probability `[0..1]` into `[0..100]` anchored at `50 == historical base_rate`.
pub fn compute_pressure_score(probability: f64, base_rate: f64) -> f64 {
    let b = base_rate.clamp(0.01, 0.99);
    let score = if probability >= b {
        50.0 + 50.0 * (probability - b) / (1.0 - b)
    } else {
        50.0 * probability / b
    };
    score.clamp(0.0, 100.0)
}

/// Map pressure score into contract cycle phase (`TEKANAN`, `SURPLUS`, `NORMAL`).
pub fn determine_cycle_phase(pressure_score: f64) -> &'static str {
    if pressure_score >= PRESSURE_THRESHOLD {
        "TEKANAN"
    } else if pressure_score <= SURPLUS_THRESHOLD {
        "SURPLUS"
    } else {
        "NORMAL"
    }
}

/// Gate publication strictly against `ROC-AUC >= 0.60` and `Brier < brier_baseline`.
pub fn evaluate_classification_eligibility(
    roc_auc: Option<f64>,
    brier: Option<f64>,
    brier_baseline: Option<f64>,
) -> (bool, String) {
    let (Some(auc), Some(b), Some(base)) = (roc_auc, brier, brier_baseline) else {
        return (false, "holdout tidak cukup untuk menilai model".into());
    };
    let mut reasons = Vec::new();
    if auc < MIN_ROC_AUC_ELIGIBLE {
        reasons.push(format!("ROC-AUC holdout {auc:.2} < {MIN_ROC_AUC_ELIGIBLE:.2}"));
    }
    if b.partial_cmp(&base) != Some(std::cmp::Ordering::Less) {
        reasons.push(format!(
            "Brier {b:.3} tidak lebih rendah dari baseline laju dasar {base:.3}"
        ));
    }
    if reasons.is_empty() {
        (true, String::new())
    } else {
        (false, reasons.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eligibility_gate_enforces_both_auc_and_brier_baseline() {
        assert!(evaluate_classification_eligibility(Some(0.72), Some(0.18), Some(0.24)).0);
        assert!(!evaluate_classification_eligibility(Some(0.55), Some(0.18), Some(0.24)).0);
        assert!(!evaluate_classification_eligibility(Some(0.72), Some(0.25), Some(0.24)).0);
        assert!(!evaluate_classification_eligibility(None, Some(0.18), Some(0.24)).0);
    }

    #[test]
    fn pressure_score_anchors_base_rate_at_50() {
        assert!((compute_pressure_score(0.35, 0.35) - 50.0).abs() < 1e-9);
        assert_eq!(determine_cycle_phase(65.0), "TEKANAN");
        assert_eq!(determine_cycle_phase(35.0), "SURPLUS");
        assert_eq!(determine_cycle_phase(50.0), "NORMAL");
    }
}
