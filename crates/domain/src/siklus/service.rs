//! Concrete `SiklusService` ensuring manual HTTP, worker cron, and ML sync execute
//! the EXACT same rule evaluation state machine.

use std::sync::Arc;

use kernel::KernelError;

use super::domain::{EvaluationOutcome, evaluate_cycle};
use super::ports::{MlFreshnessSnapshot, MlTriggerPort, SiklusRepository};

pub struct SiklusService {
    repo: Arc<dyn SiklusRepository>,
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
    pub fn new(repo: Arc<dyn SiklusRepository>, ml: Option<Arc<dyn MlTriggerPort>>) -> Self {
        Self { repo, ml }
    }

    #[tracing::instrument(skip(self))]
    pub async fn evaluate_and_transition(
        &self,
        wilayah: &str,
    ) -> Result<(EvaluationOutcome, bool), KernelError> {
        let rules = self.repo.load_active_rules().await?;
        let signal = self.repo.load_signal(&rules).await?;
        let outcome = evaluate_cycle(&rules, &signal);
        let current = self.repo.current_siklus(wilayah).await?;
        let changed = match current {
            Some((id, cur)) if cur != outcome.siklus => {
                self.repo
                    .transition_siklus(wilayah, Some(id), &outcome)
                    .await?
            }
            None => self.repo.transition_siklus(wilayah, None, &outcome).await?,
            Some(_) => false,
        };
        Ok((outcome, changed))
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
