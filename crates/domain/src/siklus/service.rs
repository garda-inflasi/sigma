//! ML freshness for the cycle views. The evaluation itself runs in `postgres_primary::siklus_engine`.

use std::sync::Arc;

use super::ports::{MlFreshnessSnapshot, MlTriggerPort};

pub struct SiklusService {
    ml: Option<Arc<dyn MlTriggerPort>>,
}

impl std::fmt::Debug for SiklusService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiklusService")
            .field("ml_configured", &self.ml.is_some())
            .finish()
    }
}

impl SiklusService {
    pub fn new(ml: Option<Arc<dyn MlTriggerPort>>) -> Self {
        Self { ml }
    }

    /// Check live ML cycle freshness (gracefully returning `degraded: true` when `mlv2` is down).
    #[tracing::instrument(skip(self))]
    pub async fn sync_ml_freshness(&self, max_age_secs: i64) -> MlFreshnessSnapshot {
        let Some(ref ml) = self.ml else {
            return MlFreshnessSnapshot {
                latest_cycle_id: None,
                latest_cycle_at: None,
                is_stale: true,
                degraded: true,
                message: "ML trigger port belum dikonfigurasi".into(),
            };
        };
        match ml.check_freshness(max_age_secs).await {
            Ok(snap) => snap,
            Err(err) => {
                tracing::warn!(error = %err, "mlv2 tidak terjangkau saat ml_sync; status degraded");
                MlFreshnessSnapshot {
                    latest_cycle_id: None,
                    latest_cycle_at: None,
                    is_stale: true,
                    degraded: true,
                    message: format!("mlv2 down: {err}"),
                }
            }
        }
    }
}
