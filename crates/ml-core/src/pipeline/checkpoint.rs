//! Per-stage DAG checkpoint metadata (`status`, `duration_ms`, `row_count`, `artifact_ref`).

use serde::{Deserialize, Serialize};

use crate::domain::cycle::StageStatus;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageCheckpoint {
    pub cycle_id: String,
    pub stage: String,
    pub status: StageStatus,
    pub duration_ms: u64,
    pub row_count: u64,
    pub artifact_ref: Option<String>,
    pub error: Option<String>,
}
