//! Silver layer writer contract (deduplicated clean series).

use crate::domain::dataset::PriceSeries;
use crate::domain::model::MlCoreError;

pub fn summarize_silver(series: &[PriceSeries]) -> Result<u64, MlCoreError> {
    let total: u64 = series.iter().map(|s| s.values.len() as u64).sum();
    Ok(total)
}
