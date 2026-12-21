//! Pure EWS rule evaluator, alert lifecycle transitions, and outbox event contract.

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

pub fn event_visible_to_scope(
    event: &EwsAlertTriggered,
    semua_wilayah: bool,
    allowed_regions: &[String],
) -> bool {
    semua_wilayah || allowed_regions.iter().any(|w| w == &event.wilayah_kode)
}
