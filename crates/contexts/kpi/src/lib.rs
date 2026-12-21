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

pub trait KpiRepo: Send + Sync {
    fn list(&self) -> Result<Vec<KpiItem>, KernelError>;
    fn history(&self, kode: &str) -> Result<Vec<KpiRiwayatPoint>, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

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
