//! ML training cycle identity, `run_origin` (`live|shadow`), and stage status contracts.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunOrigin {
    Live,
    Shadow,
}

impl RunOrigin {
    pub fn is_synthetic(self) -> bool {
        matches!(self, Self::Shadow)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Shadow => "shadow",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StageStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CycleContext {
    pub cycle_id: String,
    pub run_origin: RunOrigin,
    pub is_synthetic: bool,
}

impl CycleContext {
    pub fn new(cycle_id: impl Into<String>, run_origin: RunOrigin) -> Self {
        Self {
            cycle_id: cycle_id.into(),
            run_origin,
            is_synthetic: run_origin.is_synthetic(),
        }
    }
}
