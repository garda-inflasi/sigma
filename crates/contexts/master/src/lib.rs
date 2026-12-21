//! Pure master-data bounded context: reference entities, SoD proposal queue,
//! optimistic-locking version checks, and safe FK deletion rules.

pub mod langsung;
pub mod usulan;

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const ADMIN_SISTEM_ROLE: &str = "ADMIN_SISTEM";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Komoditas {
    pub kode: String,
    pub nama: String,
    pub satuan_kode: String,
    pub versi: i32,
    pub aktif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KomoditasVersi {
    pub komoditas_kode: String,
    pub versi: i32,
    pub nama: String,
    pub satuan_kode: String,
    pub berlaku_mulai: DateTime<Utc>,
    pub berlaku_sampai: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Wilayah {
    pub kode: String,
    pub nama: String,
    pub jenis: String,
    pub ibukota: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pasar {
    pub kode: String,
    pub nama: String,
    pub wilayah_kode: String,
    pub versi: i32,
    pub aktif: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kecamatan {
    pub kode: String,
    pub wilayah_kode: String,
    pub nama: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Satuan {
    pub kode: String,
    pub nama: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pedagang {
    pub id: Uuid,
    pub pasar_kode: String,
    pub nama: String,
    pub komoditas_utama: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LokasiSpasial {
    pub id: Uuid,
    pub wilayah_kode: String,
    pub nama: String,
    pub kategori: String,
    pub lat: f64,
    pub lng: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusUsulan {
    Menunggu,
    Disetujui,
    Ditolak,
    Dibatalkan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JenisUsulan {
    Tambah,
    Ubah,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsulanPerubahan {
    pub id: Uuid,
    pub entitas: String,
    pub target_kode: String,
    pub jenis: JenisUsulan,
    pub status: StatusUsulan,
    pub pengaju_id: Uuid,
    pub peninjau_id: Option<Uuid>,
    pub versi_dasar: Option<i32>,
    pub catatan: Option<String>,
    pub created_at: DateTime<Utc>,
}

impl UsulanPerubahan {
    /// Enforce SoD: proposer cannot approve or reject their own proposal, and proposal
    /// must be `Menunggu` with matching base version (optimistic lock).
    pub fn ensure_can_review(
        &self,
        reviewer_id: Uuid,
        current_target_version: Option<i32>,
    ) -> Result<(), KernelError> {
        if self.status != StatusUsulan::Menunggu {
            return Err(KernelError::Conflict(
                "usulan perubahan sudah diproses sebelumnya".into(),
            ));
        }
        if self.pengaju_id == reviewer_id {
            return Err(KernelError::Forbidden(
                "pelanggaran SoD: pengaju tidak boleh menyetujui atau menolak usulannya sendiri"
                    .into(),
            ));
        }
        if let (Some(base), Some(cur)) = (self.versi_dasar, current_target_version)
            && base != cur
        {
            return Err(KernelError::Conflict(format!(
                "usulan kedaluwarsa: versi dasar {base}, versi saat ini {cur}"
            )));
        }
        Ok(())
    }

    pub fn ensure_can_cancel(&self, actor_id: Uuid) -> Result<(), KernelError> {
        if self.status != StatusUsulan::Menunggu {
            return Err(KernelError::Conflict(
                "hanya usulan berstatus MENUNGGU yang dapat dibatalkan".into(),
            ));
        }
        if self.pengaju_id != actor_id {
            return Err(KernelError::Forbidden(
                "hanya pengaju sendiri yang dapat membatalkan usulan ini".into(),
            ));
        }
        Ok(())
    }
}

/// Prevent duplicate pending proposals for the same entity/key.
pub fn ensure_no_pending_duplicate(has_pending: bool, target_kode: &str) -> Result<(), KernelError> {
    if has_pending {
        return Err(KernelError::Conflict(format!(
            "masih ada usulan MENUNGGU untuk '{target_kode}'"
        )));
    }
    Ok(())
}

/// Map FK reference counts / SQLSTATE `23503` to clean 409 conflict without leaking raw SQL errors.
pub fn ensure_deletable(entitas: &str, kode: &str, ref_count: u64) -> Result<(), KernelError> {
    if ref_count > 0 {
        return Err(KernelError::Conflict(format!(
            "{entitas} '{kode}' tidak dapat dihapus karena masih dirujuk oleh {ref_count} data"
        )));
    }
    Ok(())
}

pub fn map_postgres_error_code(sqlstate: &str, entitas: &str) -> KernelError {
    match sqlstate {
        "23503" => KernelError::Conflict(format!(
            "{entitas} tidak dapat diubah/dihapus karena masih dirujuk oleh data lain"
        )),
        "23505" => KernelError::Conflict(format!("{entitas} dengan kode tersebut sudah ada")),
        _ => KernelError::Internal("kegagalan penyimpanan master data".into()),
    }
}

pub trait MasterRepo: Send + Sync {
    fn list_komoditas(&self) -> Result<Vec<Komoditas>, KernelError>;
    fn get_komoditas(&self, kode: &str) -> Result<Option<Komoditas>, KernelError>;
    fn list_wilayah(&self) -> Result<Vec<Wilayah>, KernelError>;
    fn list_pasar(&self) -> Result<Vec<Pasar>, KernelError>;
    fn list_kecamatan(&self) -> Result<Vec<Kecamatan>, KernelError>;
    fn get_usulan(&self, id: Uuid) -> Result<Option<UsulanPerubahan>, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_proposal(pengaju: Uuid) -> UsulanPerubahan {
        UsulanPerubahan {
            id: Uuid::new_v4(),
            entitas: "komoditas".into(),
            target_kode: "BRS-01".into(),
            jenis: JenisUsulan::Ubah,
            status: StatusUsulan::Menunggu,
            pengaju_id: pengaju,
            peninjau_id: None,
            versi_dasar: Some(2),
            catatan: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn proposal_sod_optimistic_lock_and_cancel_rules() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let p = sample_proposal(a);

        // Self-approval MUST fail with Forbidden.
        assert!(matches!(
            p.ensure_can_review(a, Some(2)),
            Err(KernelError::Forbidden(_))
        ));
        // Stale base version MUST fail with Conflict.
        assert!(matches!(
            p.ensure_can_review(b, Some(3)),
            Err(KernelError::Conflict(_))
        ));
        // Different reviewer on current version succeeds.
        assert!(p.ensure_can_review(b, Some(2)).is_ok());
        // Only proposer can cancel.
        assert!(matches!(
            p.ensure_can_cancel(b),
            Err(KernelError::Forbidden(_))
        ));
        assert!(p.ensure_can_cancel(a).is_ok());
    }

    #[test]
    fn duplicate_pending_fk_delete_and_sqlstate_mapping() {
        assert!(ensure_no_pending_duplicate(true, "BRS-01").is_err());
        assert!(ensure_deletable("komoditas", "BRS-01", 4).is_err());
        assert!(ensure_deletable("komoditas", "BRS-01", 0).is_ok());
        assert!(matches!(
            map_postgres_error_code("23503", "komoditas"),
            KernelError::Conflict(_)
        ));
        assert!(matches!(
            map_postgres_error_code("23505", "pasar"),
            KernelError::Conflict(_)
        ));
    }
}
