//! Gold layer writer contract (serving-ready aggregations tagged with `run_origin`).

use crate::domain::cycle::CycleContext;
use crate::domain::model::MlCoreError;

pub fn gold_partition_key(ctx: &CycleContext, dataset: &str) -> Result<String, MlCoreError> {
    if ctx.cycle_id.trim().is_empty() || dataset.trim().is_empty() {
        return Err(MlCoreError::Validation("cycle_id dan dataset wajib diisi".into()));
    }
    Ok(format!(
        "gold/{}/{}/cycle={}/part-0.parquet",
        ctx.run_origin.as_str(),
        dataset.trim(),
        ctx.cycle_id.trim()
    ))
}
