//! Explicit factor attribution builder — NEVER injects silent `0.0` for missing features.

use crate::domain::explain::{FactorAttribution, XaiSummary};

pub fn build_attribution_summary(
    commodity_code: &str,
    regency_code: &str,
    method: &str,
    features: &[(&str, Option<f64>)],
) -> XaiSummary {
    let mut factors = Vec::new();
    let mut missing_features = Vec::new();

    for &(name, maybe_val) in features {
        match maybe_val {
            Some(v) if v.is_finite() => factors.push(FactorAttribution {
                feature: name.to_string(),
                contribution: v,
            }),
            _ => {
                missing_features.push(name.to_string());
                tracing::warn!(
                    commodity = %commodity_code,
                    regency = %regency_code,
                    feature = %name,
                    "fitur XAI tidak tersedia pada panel; dicatat eksplisit di missing_features (tanpa silent 0.0)"
                );
            }
        }
    }

    factors.sort_by(|a, b| {
        b.contribution
            .abs()
            .partial_cmp(&a.contribution.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    XaiSummary {
        commodity_code: commodity_code.to_string(),
        regency_code: regency_code.to_string(),
        method: method.to_string(),
        factors,
        missing_features,
    }
}
