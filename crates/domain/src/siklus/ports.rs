//! Output ports for `siklus` & ML integration (#17, #18).

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

use super::domain::{AturanSiklus, EvaluationOutcome, KodeSiklus, SinyalSiklus};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlFreshnessSnapshot {
    pub latest_cycle_id: Option<String>,
    pub latest_cycle_at: Option<DateTime<Utc>>,
    pub is_stale: bool,
    pub degraded: bool,
    pub message: String,
}

#[async_trait]
pub trait SiklusRepository: Send + Sync {
    async fn load_active_rules(&self) -> Result<Vec<AturanSiklus>, KernelError>;
    async fn load_signal(&self, rules: &[AturanSiklus]) -> Result<SinyalSiklus, KernelError>;
    async fn current_siklus(&self, wilayah: &str) -> Result<Option<(i64, KodeSiklus)>, KernelError>;
    /// Persist cycle change with optimistic status guard (`expected_prev_id`).
    async fn transition_siklus(
        &self,
        wilayah: &str,
        expected_prev_id: Option<i64>,
        outcome: &EvaluationOutcome,
    ) -> Result<bool, KernelError>;
}

#[async_trait]
pub trait MlTriggerPort: Send + Sync {
    async fn check_freshness(&self, max_age_secs: i64) -> Result<MlFreshnessSnapshot, KernelError>;
}
