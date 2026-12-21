//! Pure cold-storage invariants mirroring DB `chk_transaksi_stok_lokasi` and temp thresholds.

use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JenisTransaksiStok {
    Masuk,
    Keluar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransaksiStok {
    pub fasilitas_asal_id: Option<Uuid>,
    pub fasilitas_tujuan_id: Option<Uuid>,
    pub jenis: JenisTransaksiStok,
    pub jumlah_kg: f64,
    pub idempotency_key: String,
    pub sumber: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelemetriPoint {
    pub fasilitas_id: Uuid,
    pub suhu_c: f64,
    pub batas_min_c: Option<f64>,
    pub batas_maks_c: Option<f64>,
}

/// Validate cold-storage stock movement (`MASUK` -> tujuan wajib; `KELUAR` -> asal wajib;
/// positive finite qty; non-empty `Idempotency-Key`).
pub fn validate_transaksi_stok(tx: &TransaksiStok) -> Result<(), KernelError> {
    if !tx.jumlah_kg.is_finite() || tx.jumlah_kg <= 0.0 {
        return Err(KernelError::Validation("jumlah_kg harus > 0".into()));
    }
    if tx.idempotency_key.trim().is_empty() {
        return Err(KernelError::Validation("header Idempotency-Key wajib diisi".into()));
    }
    match tx.jenis {
        JenisTransaksiStok::Masuk if tx.fasilitas_tujuan_id.is_none() => {
            Err(KernelError::Validation("transaksi MASUK wajib memiliki fasilitas_tujuan_id".into()))
        }
        JenisTransaksiStok::Keluar if tx.fasilitas_asal_id.is_none() => {
            Err(KernelError::Validation("transaksi KELUAR wajib memiliki fasilitas_asal_id".into()))
        }
        _ => Ok(()),
    }
}

/// Check whether a telemetry reading exceeds facility temperature thresholds.
pub fn is_out_of_temp_range(point: &TelemetriPoint) -> bool {
    let below = point.batas_min_c.is_some_and(|mn| point.suhu_c < mn);
    let above = point.batas_maks_c.is_some_and(|mx| point.suhu_c > mx);
    below || above
}
