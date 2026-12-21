//! Executive dashboard summary (`GET /v1/dashboard/eksekutif`, G1 vertical slice).

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EksekutifFilter {
    pub periode: Option<String>,
    pub wilayah_kode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RingkasanEksekutif {
    pub inflasi_mtm_pct: f64,
    pub inflasi_yoy_pct: f64,
    pub jumlah_alert_kritis: u64,
    pub jumlah_komoditas_dipantau: u64,
    pub cakupan_wilayah_aktif: u64,
    pub serapan_fiskal_pct: f64,
    pub data_env: String,
    pub diperbarui_pada: Option<DateTime<Utc>>,
}

impl RingkasanEksekutif {
    pub fn empty(data_env: impl Into<String>) -> Self {
        Self {
            inflasi_mtm_pct: 0.0,
            inflasi_yoy_pct: 0.0,
            jumlah_alert_kritis: 0,
            jumlah_komoditas_dipantau: 0,
            cakupan_wilayah_aktif: 0,
            serapan_fiskal_pct: 0.0,
            data_env: data_env.into(),
            diperbarui_pada: None,
        }
    }
}

pub trait EksekutifRepo: Send + Sync {
    fn load_summary(&self, filter: &EksekutifFilter) -> Result<RingkasanEksekutif, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_executive_summary_defaults_safely() {
        let s = RingkasanEksekutif::empty("prod");
        assert_eq!(s.inflasi_mtm_pct, 0.0);
        assert_eq!(s.data_env, "prod");
        assert!(s.diperbarui_pada.is_none());
    }
}
