//! Stage 1 (`ingest`): bronze/silver dataset count summary.

use crate::domain::dataset::PriceSeries;
use crate::domain::model::MlCoreError;

pub fn run(series: &[PriceSeries]) -> Result<u64, MlCoreError> {
    if series.is_empty() {
        return Err(MlCoreError::StageFailed {
            stage: "ingest".into(),
            reason: "tidak ada seri harga tersedia".into(),
        });
    }
    Ok(series.iter().map(|s| s.values.len() as u64).sum())
}
