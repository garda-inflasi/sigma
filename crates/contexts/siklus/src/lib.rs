//! Pure economic-cycle (`aturan_siklus`) rule engine bounded context.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KodeSiklus {
    Normal,
    Tekanan,
    Surplus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AturanSiklus {
    pub id: String,
    pub siklus: KodeSiklus,
    pub prioritas: u32,
    pub min_alert_kritis: u64,
    pub ambang_inflasi_pct: Option<f64>,
    pub ambang_deflasi_pct: Option<f64>,
    pub aktif: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SinyalSiklus {
    pub alert_kritis_aktif: u64,
    pub inflasi_mtm_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiklusAktif {
    pub kode: KodeSiklus,
    pub aturan_id: Option<String>,
    pub alasan: String,
    pub dievaluasi_pada: DateTime<Utc>,
}

/// Deterministic cycle selector: evaluates active rules ordered by ascending `prioritas`,
/// falling back to `Normal` if no rule matches.
pub fn evaluate_cycle(
    rules: &[AturanSiklus],
    signal: SinyalSiklus,
    now: DateTime<Utc>,
) -> SiklusAktif {
    let mut active: Vec<&AturanSiklus> = rules.iter().filter(|r| r.aktif).collect();
    active.sort_by_key(|r| r.prioritas);

    for r in active {
        let alert_ok = signal.alert_kritis_aktif >= r.min_alert_kritis;
        let infl_ok = r
            .ambang_inflasi_pct
            .is_none_or(|t| signal.inflasi_mtm_pct >= t);
        let defl_ok = r
            .ambang_deflasi_pct
            .is_none_or(|t| signal.inflasi_mtm_pct <= t);
        if alert_ok && infl_ok && defl_ok {
            return SiklusAktif {
                kode: r.siklus,
                aturan_id: Some(r.id.clone()),
                alasan: format!("aturan '{}' terpenuhi", r.id),
                dievaluasi_pada: now,
            };
        }
    }

    SiklusAktif {
        kode: KodeSiklus::Normal,
        aturan_id: None,
        alasan: "tidak ada aturan tekanan/surplus yang terpenuhi".into(),
        dievaluasi_pada: now,
    }
}

pub trait SiklusRepo: Send + Sync {
    fn list_rules(&self) -> Result<Vec<AturanSiklus>, KernelError>;
    fn get_active(&self) -> Result<SiklusAktif, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_tekanan_surplus_and_normal_deterministically() {
        let rules = vec![
            AturanSiklus {
                id: "R-TEKANAN".into(),
                siklus: KodeSiklus::Tekanan,
                prioritas: 1,
                min_alert_kritis: 1,
                ambang_inflasi_pct: Some(0.5),
                ambang_deflasi_pct: None,
                aktif: true,
            },
            AturanSiklus {
                id: "R-SURPLUS".into(),
                siklus: KodeSiklus::Surplus,
                prioritas: 2,
                min_alert_kritis: 0,
                ambang_inflasi_pct: None,
                ambang_deflasi_pct: Some(-0.5),
                aktif: true,
            },
        ];
        let now = Utc::now();

        assert_eq!(
            evaluate_cycle(&rules, SinyalSiklus { alert_kritis_aktif: 2, inflasi_mtm_pct: 0.8 }, now).kode,
            KodeSiklus::Tekanan
        );
        assert_eq!(
            evaluate_cycle(&rules, SinyalSiklus { alert_kritis_aktif: 0, inflasi_mtm_pct: -0.9 }, now).kode,
            KodeSiklus::Surplus
        );
        assert_eq!(
            evaluate_cycle(&rules, SinyalSiklus { alert_kritis_aktif: 0, inflasi_mtm_pct: 0.1 }, now).kode,
            KodeSiklus::Normal
        );
    }
}
