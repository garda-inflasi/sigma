//! Pure ingestion domain invariants: payload validation, deduplication, idempotency,
//! and anti-double-run guard.

use std::collections::HashSet;

use kernel::KernelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SumberDataStatus {
    Aktif,
    Nonaktif,
    Gangguan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EksekusiStatus {
    Berjalan,
    Berhasil,
    Gagal,
    Sebagian,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SumberData {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub endpoint_url: String,
    pub status: SumberDataStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPayloadItem {
    pub external_id: String,
    pub komoditas_kode: Option<String>,
    pub wilayah_kode: Option<String>,
    pub tanggal: String,
    pub payload: Value,
}

/// Deterministic idempotency key for bronze-layer ingestion writes.
pub fn build_idempotency_key(sumber_kode: &str, tanggal: &str, external_id: &str) -> String {
    format!(
        "{}:{}:{}",
        sumber_kode.trim().to_ascii_lowercase(),
        tanggal.trim(),
        external_id.trim()
    )
}

/// Reject concurrent execution of the same source (mirrors `uq_eksekusi_sumber_berjalan`).
pub fn ensure_no_active_run(sumber_id: &str, has_active_run: bool) -> Result<(), KernelError> {
    if has_active_run {
        return Err(KernelError::Conflict(format!(
            "eksekusi sumber '{sumber_id}' sedang BERJALAN (anti run ganda)"
        )));
    }
    Ok(())
}

/// Validate a batch of raw payloads before persisting to `data_mentah`.
pub fn validate_ingestion_batch(items: &[RawPayloadItem]) -> Result<(), KernelError> {
    for (idx, item) in items.iter().enumerate() {
        if item.external_id.trim().is_empty() {
            return Err(KernelError::Validation(format!(
                "item[{idx}].external_id wajib diisi"
            )));
        }
        if item.tanggal.trim().is_empty() {
            return Err(KernelError::Validation(format!(
                "item[{idx}].tanggal wajib diisi"
            )));
        }
        if item.payload.is_null() {
            return Err(KernelError::Validation(format!(
                "item[{idx}].payload tidak boleh null"
            )));
        }
    }
    Ok(())
}

/// Deduplicate items in-order using deterministic `(sumber_kode, tanggal, external_id)` key.
/// Returns `(unique_items, duplicate_count)`.
pub fn deduplicate_by_key(
    sumber_kode: &str,
    items: Vec<RawPayloadItem>,
) -> (Vec<RawPayloadItem>, usize) {
    let mut seen = HashSet::with_capacity(items.len());
    let mut unique = Vec::with_capacity(items.len());
    let mut duplicates = 0usize;
    for item in items {
        let key = build_idempotency_key(sumber_kode, &item.tanggal, &item.external_id);
        if seen.insert(key) {
            unique.push(item);
        } else {
            duplicates += 1;
        }
    }
    (unique, duplicates)
}
