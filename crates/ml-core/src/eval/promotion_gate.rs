//! Fail-closed promotion gate checking MAPE & minimum sample count.

use crate::domain::eval::{EvaluationMetrics, PromotionDecision};

pub fn evaluate_promotion_gate(
    metrics: &EvaluationMetrics,
    max_mape_pct: f64,
    min_samples: usize,
) -> PromotionDecision {
    if metrics.sample_count < min_samples {
        return PromotionDecision {
            approved: false,
            reason: format!(
                "sampel tidak cukup ({} < {})",
                metrics.sample_count, min_samples
            ),
        };
    }
    if metrics.mape > max_mape_pct {
        return PromotionDecision {
            approved: false,
            reason: format!(
                "MAPE melebihi ambang ({:.2}% > {:.2}%)",
                metrics.mape, max_mape_pct
            ),
        };
    }
    PromotionDecision {
        approved: true,
        reason: "lulus promotion gate".into(),
    }
}
