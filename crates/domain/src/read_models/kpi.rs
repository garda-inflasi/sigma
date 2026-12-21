//! KPI read-model port (#16) & formula-injection-safe CSV cell sanitizer.

use async_trait::async_trait;
use kernel::KernelError;
use serde_json::Value;

#[async_trait]
pub trait KpiReadPort: Send + Sync {
    async fn list_kpi(&self, wilayah: Option<&str>) -> Result<Vec<Value>, KernelError>;
    async fn riwayat_kpi(&self, kode: &str, wilayah: Option<&str>) -> Result<Vec<Value>, KernelError>;
}

/// Sanitize a single CSV field against spreadsheet formula injection (`=`, `+`, `-`, `@`, tab, CR).
pub fn sanitize_csv_cell(raw: &str) -> String {
    let needs_prefix = raw
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'));
    let safe = if needs_prefix {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}
