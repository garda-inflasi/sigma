//! Single pure state machine for `siklus_ekonomi` (`ALERT_EWS` AND `INFLASI_MTM`).
//!
//! Replaces the 3 divergent implementations previously split across `contexts/siklus`,
//! `worker_ops.rs` (ALERT_EWS only), and `ops_17_21.rs` (hardcoded `critical_alerts > 0 || active_alerts >= 5`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum KodeSiklus {
    Normal,
    Tekanan,
    Surplus,
}

impl KodeSiklus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Tekanan => "TEKANAN",
            Self::Surplus => "SURPLUS",
        }
    }

    pub fn from_db_str(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "TEKANAN" => Self::Tekanan,
            "SURPLUS" => Self::Surplus,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AturanSiklus {
    pub kode: String,
    pub siklus: KodeSiklus,
    pub indikator: String,
    pub jenis_ews: Option<String>,
    pub severity_min: Option<String>,
    pub jumlah_min: i64,
    pub ambang: Option<f64>,
    pub prioritas: i32,
    pub aktif: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SinyalSiklus {
    /// Count of active EWS alerts keyed by `(jenis_ews, severity_min)` bucket or rule code.
    pub alert_counts_by_rule: BTreeMap<String, i64>,
    /// Actual MTM inflation percentage (`None` when data is unavailable — NEVER silent `0.0`).
    pub inflasi_mtm_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvaluationOutcome {
    pub siklus: KodeSiklus,
    pub matched_rule: Option<String>,
    pub indikator_dipakai: Option<String>,
    /// Explicitly `false` when an `INFLASI_MTM` rule exists but MTM data was unavailable.
    pub data_tersedia: bool,
    pub alasan: String,
}

/// Evaluate active `aturan_siklus` rows ordered by ascending `prioritas`.
///
/// Supports both `ALERT_EWS` and `INFLASI_MTM` rules cleanly without silent hardcode `0.0`.
pub fn evaluate_cycle(rules: &[AturanSiklus], signal: &SinyalSiklus) -> EvaluationOutcome {
    let mut active: Vec<&AturanSiklus> = rules.iter().filter(|r| r.aktif).collect();
    active.sort_by_key(|r| r.prioritas);

    let mut missing_mtm = false;

    for rule in active {
        match rule.indikator.trim().to_ascii_uppercase().as_str() {
            "ALERT_EWS" => {
                let count = signal
                    .alert_counts_by_rule
                    .get(&rule.kode)
                    .copied()
                    .unwrap_or(0);
                if count >= rule.jumlah_min.max(1) {
                    return EvaluationOutcome {
                        siklus: rule.siklus,
                        matched_rule: Some(rule.kode.clone()),
                        indikator_dipakai: Some("ALERT_EWS".into()),
                        data_tersedia: true,
                        alasan: format!(
                            "aturan '{}' (ALERT_EWS: {count} >= {}) terpenuhi",
                            rule.kode,
                            rule.jumlah_min.max(1)
                        ),
                    };
                }
            }
            "INFLASI_MTM" => {
                let Some(mtm) = signal.inflasi_mtm_pct else {
                    missing_mtm = true;
                    continue;
                };
                let Some(ambang) = rule.ambang else {
                    continue;
                };
                let matched = match rule.siklus {
                    KodeSiklus::Surplus => mtm <= ambang,
                    _ => mtm >= ambang,
                };
                if matched {
                    return EvaluationOutcome {
                        siklus: rule.siklus,
                        matched_rule: Some(rule.kode.clone()),
                        indikator_dipakai: Some("INFLASI_MTM".into()),
                        data_tersedia: true,
                        alasan: format!(
                            "aturan '{}' (INFLASI_MTM: {mtm:.2}% vs ambang {ambang:.2}%) terpenuhi",
                            rule.kode
                        ),
                    };
                }
            }
            _ => {}
        }
    }

    EvaluationOutcome {
        siklus: KodeSiklus::Normal,
        matched_rule: None,
        indikator_dipakai: None,
        data_tersedia: !missing_mtm,
        alasan: if missing_mtm {
            "tidak ada aturan aktif terpenuhi (catatan: data INFLASI_MTM belum tersedia)".into()
        } else {
            "tidak ada aturan tekanan/surplus yang terpenuhi".into()
        },
    }
}
