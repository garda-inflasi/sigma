//! Pure master data invariants: SoD (`pengaju != penyetuju`) and optimistic `ETag`/`If-Match`.

use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UsulanStatus {
    Menunggu,
    Disetujui,
    Ditolak,
    Dibatalkan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsulanPerubahan {
    pub id: Uuid,
    pub entitas: String,
    pub kode: String,
    pub status: UsulanStatus,
    pub diajukan_oleh: Uuid,
    pub diputuskan_oleh: Option<Uuid>,
    pub versi: i64,
}

/// Enforce Separation of Duties: submitter cannot approve/reject their own master change proposal.
pub fn ensure_usulan_sod(usulan: &UsulanPerubahan, actor_id: Uuid) -> Result<(), KernelError> {
    if usulan.status != UsulanStatus::Menunggu {
        return Err(KernelError::Conflict(
            "usulan perubahan master sudah diputuskan atau dibatalkan".into(),
        ));
    }
    if usulan.diajukan_oleh == actor_id {
        return Err(KernelError::Forbidden(
            "pengaju tidak boleh menyetujui atau menolak usulan perubahannya sendiri (SoD)".into(),
        ));
    }
    Ok(())
}

/// Enforce optimistic locking via HTTP `If-Match` header against current entity version.
pub fn validate_etag_match(expected_version: i64, if_match_header: Option<&str>) -> Result<(), KernelError> {
    let Some(raw) = if_match_header.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let clean = raw.trim_matches('"');
    let parsed = clean
        .parse::<i64>()
        .map_err(|_| KernelError::Validation("header If-Match tidak valid".into()))?;
    if parsed != expected_version {
        return Err(KernelError::Conflict(format!(
            "konflik versi: If-Match={parsed}, versi terkini={expected_version}"
        )));
    }
    Ok(())
}
