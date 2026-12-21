//! Output ports for `siklus` & ML integration (#17, #18).

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlFreshnessSnapshot {
    pub latest_cycle_id: Option<String>,
    pub latest_cycle_at: Option<DateTime<Utc>>,
    pub is_stale: bool,
    pub degraded: bool,
    pub message: String,
}

#[async_trait]
pub trait MlTriggerPort: Send + Sync {
    async fn check_freshness(&self, max_age_secs: i64) -> Result<MlFreshnessSnapshot, KernelError>;
}
