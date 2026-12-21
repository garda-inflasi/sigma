//! Concrete `EwsService` unifying rule evaluation across HTTP and `worker/jobs/ews.rs`.

use std::sync::Arc;

use chrono::Utc;
use kernel::KernelError;
use uuid::Uuid;

use super::domain::{AlertEws, AlertLevel, AlertStatus, EwsAlertTriggered};
use super::ports::{AlertStreamBus, EwsRepository};

pub struct EwsService {
    repo: Arc<dyn EwsRepository>,
    bus: Option<Arc<dyn AlertStreamBus>>,
}

impl std::fmt::Debug for EwsService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EwsService")
            .field("bus_configured", &self.bus.is_some())
            .finish()
    }
}

impl EwsService {
    pub fn new(repo: Arc<dyn EwsRepository>, bus: Option<Arc<dyn AlertStreamBus>>) -> Self {
        Self { repo, bus }
    }

    /// Evaluate observed price deltas against active `aturan_ews` thresholds and emit outbox/SSE events.
    #[tracing::instrument(skip(self, observations))]
    pub async fn evaluate_observations(
        &self,
        observations: &[(String, String, f64)],
    ) -> Result<Vec<AlertEws>, KernelError> {
        let rules = self.repo.load_active_rules().await?;
        let mut created = Vec::new();
        for (wilayah, komoditas, delta_pct) in observations {
            let level = rules
                .iter()
                .filter(|r| r.aktif && r.komoditas_kode == *komoditas)
                .map(|r| r.evaluate(*delta_pct))
                .max()
                .unwrap_or(AlertLevel::Normal);
            if level == AlertLevel::Normal {
                continue;
            }
            let now = Utc::now();
            let alert = AlertEws {
                id: Uuid::new_v4(),
                wilayah_kode: wilayah.clone(),
                komoditas_kode: komoditas.clone(),
                level,
                status: AlertStatus::Baru,
                delta_pct: *delta_pct,
                created_at: now,
            };
            self.repo.record_alert(&alert).await?;
            if let Some(ref bus) = self.bus {
                let ev = EwsAlertTriggered {
                    event_id: Uuid::new_v4(),
                    alert_id: alert.id,
                    wilayah_kode: alert.wilayah_kode.clone(),
                    komoditas_kode: alert.komoditas_kode.clone(),
                    level: alert.level,
                    delta_pct: alert.delta_pct,
                    occurred_at: now,
                };
                if let Err(err) = bus.publish(&ev).await {
                    tracing::warn!(error = %err, alert_id = %alert.id, "gagal publish event EWS ke stream bus");
                }
            }
            created.push(alert);
        }
        Ok(created)
    }
}
