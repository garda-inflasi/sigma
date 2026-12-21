//! EWS signal builder ensuring `KRITIS` signals are NEVER suppressed by cooldown.
//!
//! Mirrors `apps/ml/src/garda_ml/postprocessing/signal_builder.py`.

use std::collections::BTreeSet;

use ml_domain::entities::{AlertSignal, RiskPrediction};
use ml_domain::enums::SeverityLevel;

/// Emit `TEKANAN_INFLASI` signals strictly for **eligible** risk predictions (`is_eligible == true`).
pub fn build_pressure_signals(predictions: &[RiskPrediction]) -> Vec<AlertSignal> {
    predictions
        .iter()
        .filter(|p| p.is_eligible)
        .filter(|p| p.cycle_phase.as_deref() == Some("TEKANAN"))
        .map(|p| {
            let score = p.pressure_score.unwrap_or(0.0);
            let severity = if score >= 80.0 {
                SeverityLevel::Critical
            } else if score >= 60.0 {
                SeverityLevel::Alert
            } else {
                SeverityLevel::Watch
            };
            AlertSignal {
                signal_key: format!("TEKANAN_INFLASI:{}", p.regency_code),
                severity,
                signal_type: "TEKANAN_INFLASI".into(),
                commodity_code: None,
                regency_code: Some(p.regency_code.clone()),
                value: Some(score),
                threshold: Some(60.0),
                method: p.target_type.clone(),
                title: format!("Tekanan inflasi wilayah {}", p.regency_code),
                message: format!("Skor tekanan {score:.1} (probabilitas {:.1}%).", p.probability * 100.0),
                is_active: true,
            }
        })
        .collect()
}

/// Apply cooldown deduplication while guaranteeing `KRITIS` signals are NEVER suppressed.
pub fn consolidate_ews_signals(
    candidates: Vec<AlertSignal>,
    cooldown_keys: &BTreeSet<String>,
) -> Vec<AlertSignal> {
    candidates
        .into_iter()
        .filter(|sig| sig.severity == SeverityLevel::Critical || !cooldown_keys.contains(&sig.signal_key))
        .collect()
}

/// Mark previously active signals absent from `current` as recovered (`is_active = false`).
pub fn mark_recovered_signals(current: &[AlertSignal], previous_active: &[AlertSignal]) -> Vec<AlertSignal> {
    let active_keys: BTreeSet<&str> = current.iter().map(|s| s.signal_key.as_str()).collect();
    previous_active
        .iter()
        .filter(|prev| !active_keys.contains(prev.signal_key.as_str()))
        .map(|prev| AlertSignal {
            is_active: false,
            ..prev.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_signals_are_never_filtered_by_cooldown_and_ineligible_risk_emits_nothing() {
        let ineligible = RiskPrediction {
            regency_code: "1171".into(),
            target_type: "INDEKS_PANGAN".into(),
            probability: 0.9,
            pressure_score: Some(90.0),
            cycle_phase: Some("TEKANAN".into()),
            label: None,
            is_eligible: false,
            reason: "ROC-AUC < 0.60".into(),
            payload: Default::default(),
        };
        assert!(build_pressure_signals(&[ineligible]).is_empty());

        let crit = AlertSignal {
            signal_key: "K1".into(),
            severity: SeverityLevel::Critical,
            signal_type: "ANOMALI_HARGA".into(),
            commodity_code: Some("CBM-KRT".into()),
            regency_code: Some("1171".into()),
            value: Some(30.0),
            threshold: Some(25.0),
            method: "zscore_musiman".into(),
            title: "kritis".into(),
            message: "msg".into(),
            is_active: true,
        };
        let watch = AlertSignal {
            signal_key: "W1".into(),
            severity: SeverityLevel::Watch,
            ..crit.clone()
        };
        let cooldown = BTreeSet::from(["K1".into(), "W1".into()]);
        let kept = consolidate_ews_signals(vec![crit, watch], &cooldown);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].signal_key, "K1");
    }
}
