//! 5-stage DAG orchestrator recording per-stage checkpoints and isolating stage failures.

use std::time::Instant;

use crate::domain::cycle::{CycleContext, StageStatus};
use crate::domain::dataset::PriceSeries;
use crate::domain::explain::XaiSummary;
use crate::domain::model::{MlCoreError, ModelFamily};

use super::artifacts::stage_artifact_key;
use super::checkpoint::StageCheckpoint;
use super::stages;

#[derive(Debug, Clone)]
pub struct DagOutput {
    pub checkpoints: Vec<StageCheckpoint>,
    pub forecasts: Vec<Vec<[f64; 3]>>,
    pub xai: Vec<XaiSummary>,
}

/// Run `ingest -> features -> train -> eval -> post` with per-stage checkpoints.
/// On failure in `train`, `eval` and `post` are recorded as `Skipped` (never overwritten as succeeded).
pub fn run_dag(
    ctx: &CycleContext,
    series: &[PriceSeries],
    weather_samples: &[f64],
    family: ModelFamily,
    horizons: &[u32],
) -> Result<DagOutput, (MlCoreError, Vec<StageCheckpoint>)> {
    let mut checkpoints = Vec::with_capacity(5);

    // 1. ingest
    let t0 = Instant::now();
    let row_count = match stages::ingest::run(series) {
        Ok(n) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "ingest".into(),
                status: StageStatus::Succeeded,
                duration_ms: t0.elapsed().as_millis() as u64,
                row_count: n,
                artifact_ref: Some(stage_artifact_key(ctx, "ingest", "silver.parquet")),
                error: None,
            });
            n
        }
        Err(err) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "ingest".into(),
                status: StageStatus::Failed,
                duration_ms: t0.elapsed().as_millis() as u64,
                row_count: 0,
                artifact_ref: None,
                error: Some(err.to_string()),
            });
            return Err((err, checkpoints));
        }
    };

    // 2. features
    let t1 = Instant::now();
    let panel = match stages::features::run(ctx, series, weather_samples) {
        Ok(p) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "features".into(),
                status: StageStatus::Succeeded,
                duration_ms: t1.elapsed().as_millis() as u64,
                row_count: p.metadata.row_count,
                artifact_ref: Some(stage_artifact_key(ctx, "features", "panel.parquet")),
                error: None,
            });
            p
        }
        Err(err) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "features".into(),
                status: StageStatus::Failed,
                duration_ms: t1.elapsed().as_millis() as u64,
                row_count: 0,
                artifact_ref: None,
                error: Some(err.to_string()),
            });
            return Err((err, checkpoints));
        }
    };

    // 3. train
    let t2 = Instant::now();
    let forecasts = match stages::train::run(series, family, horizons) {
        Ok(f) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "train".into(),
                status: StageStatus::Succeeded,
                duration_ms: t2.elapsed().as_millis() as u64,
                row_count: f.len() as u64,
                artifact_ref: Some(stage_artifact_key(ctx, "train", "model.safetensors")),
                error: None,
            });
            f
        }
        Err(err) => {
            checkpoints.push(StageCheckpoint {
                cycle_id: ctx.cycle_id.clone(),
                stage: "train".into(),
                status: StageStatus::Failed,
                duration_ms: t2.elapsed().as_millis() as u64,
                row_count: 0,
                artifact_ref: None,
                error: Some(err.to_string()),
            });
            for skipped in ["eval", "post"] {
                checkpoints.push(StageCheckpoint {
                    cycle_id: ctx.cycle_id.clone(),
                    stage: skipped.into(),
                    status: StageStatus::Skipped,
                    duration_ms: 0,
                    row_count: 0,
                    artifact_ref: None,
                    error: Some("dilewati karena tahap train gagal".into()),
                });
            }
            return Err((err, checkpoints));
        }
    };

    // 4. eval (compare last actual vs first horizon median where available)
    let t3 = Instant::now();
    let actual: Vec<f64> = series.iter().filter_map(|s| s.values.last().copied()).collect();
    let predicted: Vec<f64> = forecasts
        .iter()
        .filter_map(|f| f.first().map(|q| q[1]))
        .collect();
    if let Ok(m) = stages::eval::run(&actual, &predicted) {
        checkpoints.push(StageCheckpoint {
            cycle_id: ctx.cycle_id.clone(),
            stage: "eval".into(),
            status: StageStatus::Succeeded,
            duration_ms: t3.elapsed().as_millis() as u64,
            row_count: m.sample_count as u64,
            artifact_ref: Some(stage_artifact_key(ctx, "eval", "metrics.json")),
            error: None,
        });
    } else {
        checkpoints.push(StageCheckpoint {
            cycle_id: ctx.cycle_id.clone(),
            stage: "eval".into(),
            status: StageStatus::Skipped,
            duration_ms: t3.elapsed().as_millis() as u64,
            row_count,
            artifact_ref: None,
            error: None,
        });
    }

    // 5. post
    let t4 = Instant::now();
    let xai = stages::post::run(&panel);
    checkpoints.push(StageCheckpoint {
        cycle_id: ctx.cycle_id.clone(),
        stage: "post".into(),
        status: StageStatus::Succeeded,
        duration_ms: t4.elapsed().as_millis() as u64,
        row_count: xai.len() as u64,
        artifact_ref: Some(stage_artifact_key(ctx, "post", "xai.json")),
        error: None,
    });

    Ok(DagOutput {
        checkpoints,
        forecasts,
        xai,
    })
}
