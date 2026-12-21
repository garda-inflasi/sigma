//! Artifact key naming helper scoped by `run_origin` and `cycle_id`.

use crate::domain::cycle::CycleContext;

pub fn stage_artifact_key(ctx: &CycleContext, stage: &str, filename: &str) -> String {
    format!(
        "mlv2/{}/cycle={}/stage={}/{}",
        ctx.run_origin.as_str(),
        ctx.cycle_id,
        stage,
        filename
    )
}
