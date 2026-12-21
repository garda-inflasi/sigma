//! Pure Early Warning System (EWS) bounded context: deterministic threshold rule engine,
//! alert lifecycle transitions, outbox event contract (`intervensi`/`siklus`), and SSE scope filter.

pub mod mesin;

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertLevel {
    Normal,
    Waspada,
    Siaga,
    Kritis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertStatus {
    Baru,
    Diakui,
    Dieskalasi,
    Selesai,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AturanEws {
    pub id: String,
    pub komoditas_kode: String,
    pub ambang_waspada_pct: f64,
    pub ambang_siaga_pct: f64,
    pub ambang_kritis_pct: f64,
    pub aktif: bool,
}

impl AturanEws {
    /// Deterministic threshold evaluation against percentage price deviation.
    pub fn evaluate(&self, delta_pct: f64) -> AlertLevel {
        if !self.aktif || !delta_pct.is_finite() {
            return AlertLevel::Normal;
        }
        if delta_pct >= self.ambang_kritis_pct {
            AlertLevel::Kritis
        } else if delta_pct >= self.ambang_siaga_pct {
            AlertLevel::Siaga
        } else if delta_pct >= self.ambang_waspada_pct {
            AlertLevel::Waspada
        } else {
            AlertLevel::Normal
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertEws {
    pub id: Uuid,
    pub wilayah_kode: String,
    pub komoditas_kode: String,
    pub level: AlertLevel,
    pub status: AlertStatus,
    pub delta_pct: f64,
    pub created_at: DateTime<Utc>,
}

impl AlertEws {
    pub fn acknowledge(&mut self) -> Result<(), KernelError> {
        if self.status != AlertStatus::Baru {
            return Err(KernelError::Conflict(
                "hanya alert berstatus BARU yang dapat diakui".into(),
            ));
        }
        self.status = AlertStatus::Diakui;
        Ok(())
    }

    pub fn escalate(&mut self) -> Result<(), KernelError> {
        if matches!(self.status, AlertStatus::Selesai | AlertStatus::Dieskalasi) {
            return Err(KernelError::Conflict(
                "alert sudah dieskalasi atau selesai".into(),
            ));
        }
        self.status = AlertStatus::Dieskalasi;
        Ok(())
    }
}

/// Outbox event emitted atomically to notify `intervensi` & `siklus` without double-triggers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EwsAlertTriggered {
    pub event_id: Uuid,
    pub alert_id: Uuid,
    pub wilayah_kode: String,
    pub komoditas_kode: String,
    pub level: AlertLevel,
    pub delta_pct: f64,
    pub occurred_at: DateTime<Utc>,
}

/// Filter SSE stream events to caller's region scope.
pub fn event_visible_to_scope(
    event: &EwsAlertTriggered,
    semua_wilayah: bool,
    allowed_regions: &[String],
) -> bool {
    semua_wilayah || allowed_regions.iter().any(|w| w == &event.wilayah_kode)
}

pub trait AlertStreamBus: Send + Sync {
    fn publish(&self, event: &EwsAlertTriggered) -> Result<(), KernelError>;
}

pub trait WebPushSender: Send + Sync {
    /// Returns `Ok(true)` if delivered, `Ok(false)` if subscription expired (`404`/`410 Gone`).
    fn send_push(&self, endpoint: &str, payload: &[u8]) -> Result<bool, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_engine_transitions_and_sse_scope_filtering() {
        let rule = AturanEws {
            id: "R1".into(),
            komoditas_kode: "CBR-01".into(),
            ambang_waspada_pct: 5.0,
            ambang_siaga_pct: 10.0,
            ambang_kritis_pct: 20.0,
            aktif: true,
        };
        assert_eq!(rule.evaluate(2.0), AlertLevel::Normal);
        assert_eq!(rule.evaluate(6.5), AlertLevel::Waspada);
        assert_eq!(rule.evaluate(12.0), AlertLevel::Siaga);
        assert_eq!(rule.evaluate(25.0), AlertLevel::Kritis);
        assert_eq!(rule.evaluate(f64::NAN), AlertLevel::Normal);

        let mut alert = AlertEws {
            id: Uuid::new_v4(),
            wilayah_kode: "1171".into(),
            komoditas_kode: "CBR-01".into(),
            level: AlertLevel::Kritis,
            status: AlertStatus::Baru,
            delta_pct: 25.0,
            created_at: Utc::now(),
        };
        alert.acknowledge().unwrap();
        assert_eq!(alert.status, AlertStatus::Diakui);
        assert!(alert.acknowledge().is_err());
        alert.escalate().unwrap();
        assert_eq!(alert.status, AlertStatus::Dieskalasi);

        let evt = EwsAlertTriggered {
            event_id: Uuid::new_v4(),
            alert_id: alert.id,
            wilayah_kode: "1171".into(),
            komoditas_kode: "CBR-01".into(),
            level: AlertLevel::Kritis,
            delta_pct: 25.0,
            occurred_at: Utc::now(),
        };
        assert!(event_visible_to_scope(&evt, false, &["1171".into()]));
        assert!(!event_visible_to_scope(&evt, false, &["1174".into()]));
    }
}
