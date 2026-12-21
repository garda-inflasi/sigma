//! Pure KPI bounded context: entities, CSV export formula-injection safety, and repo port.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KpiItem {
    pub kode: String,
    pub nama: String,
    pub nilai: f64,
    pub target: f64,
    pub satuan: String,
    pub diperbarui_pada: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KpiRiwayatPoint {
    pub kode: String,
    pub periode: String,
    pub nilai: f64,
}

/// Neutralize CSV formula prefixes (`=`, `+`, `-`, `@`, `\t`, `\r`) and quote safely.
pub fn escape_csv_cell(value: &str) -> String {
    let safe = if value
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if safe.contains([',', '"', '\n']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

pub fn export_kpis_csv(items: &[KpiItem]) -> String {
    let mut out = String::from("kode,nama,nilai,target,satuan,diperbarui_pada\n");
    for item in items {
        out.push_str(&format!(
            "{},{},{:.4},{:.4},{},{}\n",
            escape_csv_cell(&item.kode),
            escape_csv_cell(&item.nama),
            item.nilai,
            item.target,
            escape_csv_cell(&item.satuan),
            item.diperbarui_pada.to_rfc3339()
        ));
    }
    out
}

/// Achievement of a value against its target. A missing value or target is said as such, not counted as a failure.
pub fn status_capaian(turun: bool, nilai: Option<f64>, target: Option<(f64, Option<f64>)>) -> &'static str {
    let Some(nilai) = nilai else { return "MENUNGGU_DATA" };
    let Some((target, waspada)) = target else { return "TANPA_TARGET" };
    let mencapai = |batas: f64| if turun { nilai <= batas } else { nilai >= batas };
    if mencapai(target) {
        "TERCAPAI"
    } else if waspada.is_some_and(mencapai) {
        "WASPADA"
    } else {
        "TIDAK_TERCAPAI"
    }
}

pub trait KpiRepo: Send + Sync {
    fn list(&self) -> Result<Vec<KpiItem>, KernelError>;
    fn history(&self, kode: &str) -> Result<Vec<KpiRiwayatPoint>, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn achievement_follows_the_direction_that_is_good() {
        let target = Some((90.0, Some(75.0)));
        let naik = |n| status_capaian(false, Some(n), target);
        assert_eq!([naik(90.0), naik(80.0), naik(10.0)], ["TERCAPAI", "WASPADA", "TIDAK_TERCAPAI"]);
        let turun = |n| status_capaian(true, Some(n), Some((10.0, Some(15.0))));
        assert_eq!([turun(9.0), turun(12.0), turun(20.0)], ["TERCAPAI", "WASPADA", "TIDAK_TERCAPAI"]);
        assert_eq!(status_capaian(false, None, target), "MENUNGGU_DATA");
        assert_eq!(status_capaian(false, Some(1.0), None), "TANPA_TARGET");
    }

    #[test]
    fn csv_export_neutralizes_formula_injection_and_quotes_commas() {
        let csv = export_kpis_csv(&[KpiItem {
            kode: "KPI-01".into(),
            nama: "=SUM(A1), Inflasi".into(),
            nilai: 0.35,
            target: 0.5,
            satuan: "%".into(),
            diperbarui_pada: DateTime::parse_from_rfc3339("2026-12-20T00:00:00Z")
                .unwrap()
                .to_utc(),
        }]);
        assert!(csv.contains("\"'=SUM(A1), Inflasi\""));
        assert!(!csv.contains(",=SUM(A1)"));
    }
}
