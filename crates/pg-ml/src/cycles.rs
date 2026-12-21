//! Per-stage DAG checkpoint metadata per `cycle_id` (`#27`).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StageCheckpoint {
    pub cycle_id: String,
    pub stage: String,
    pub status: String,
    pub duration_ms: u64,
    pub row_count: u64,
    pub artifact_ref: Option<String>,
}

impl StageCheckpoint {
    pub fn succeeded(
        cycle_id: impl Into<String>,
        stage: impl Into<String>,
        duration_ms: u64,
        row_count: u64,
        artifact_ref: Option<String>,
    ) -> Self {
        Self {
            cycle_id: cycle_id.into(),
            stage: stage.into(),
            status: "SUCCEEDED".into(),
            duration_ms,
            row_count,
            artifact_ref,
        }
    }

    pub fn is_succeeded(&self) -> bool {
        self.status == "SUCCEEDED"
    }
}
