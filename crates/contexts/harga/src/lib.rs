//! Pure price & validation bounded context: 3-role SoD (`000128`), `CakupanPeran`,
//! `kernel::Rupiah` (zero `f64`), versioning, and lineage.

pub mod application;
pub mod domain;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

pub use domain::{transisi, validasi};

use chrono::{DateTime, Utc};
use kernel::{KernelError, Rupiah};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusHarga {
    MenungguValidasi,
    Tervalidasi,
    Ditolak,
    Dipublikasi,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntriHarga {
    pub id: Uuid,
    pub wilayah_kode: String,
    pub pasar_kode: String,
    pub komoditas_kode: String,
    pub harga: Rupiah,
    pub versi: i32,
    pub status: StatusHarga,
    pub pencatat_id: Uuid,
    pub validator_id: Option<Uuid>,
    pub penerbit_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntriHargaVersi {
    pub entri_id: Uuid,
    pub versi: i32,
    pub harga: Rupiah,
    pub status: StatusHarga,
    pub actor_id: Uuid,
    pub waktu: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageNode {
    pub tahap: String,
    pub aktor_id: Option<Uuid>,
    pub waktu: DateTime<Utc>,
    pub catatan: Option<String>,
}

/// Fail-closed row-level scope filter for a caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CakupanPeran {
    pub semua_wilayah: bool,
    pub wilayah_kode: Vec<String>,
    pub semua_komoditas: bool,
    pub komoditas_kode: Vec<String>,
}

impl CakupanPeran {
    pub fn allows(&self, wilayah: &str, komoditas: &str) -> bool {
        let w_ok = self.semua_wilayah || self.wilayah_kode.iter().any(|w| w == wilayah);
        let k_ok = self.semua_komoditas || self.komoditas_kode.iter().any(|k| k == komoditas);
        w_ok && k_ok
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SodViolation {
    pub reason: String,
    /// Audit outcome MUST always be recorded as `DITOLAK`.
    pub audit_hasil: &'static str,
}

impl EntriHarga {
    /// Enforce 3-role SoD: validator MUST NOT be the recorder (`pencatat_id`).
    pub fn validate_by(&mut self, validator_id: Uuid) -> Result<(), SodViolation> {
        if self.status != StatusHarga::MenungguValidasi {
            return Err(SodViolation {
                reason: "status entri tidak menunggu validasi".into(),
                audit_hasil: "DITOLAK",
            });
        }
        if self.pencatat_id == validator_id {
            return Err(SodViolation {
                reason: "pelanggaran SoD: pencatat tidak boleh memvalidasi entrinya sendiri".into(),
                audit_hasil: "DITOLAK",
            });
        }
        self.status = StatusHarga::Tervalidasi;
        self.validator_id = Some(validator_id);
        self.versi += 1;
        Ok(())
    }

    /// Enforce 3-role SoD: publisher MUST NOT be the validator OR recorder.
    pub fn publish_by(&mut self, publisher_id: Uuid) -> Result<(), SodViolation> {
        if self.status != StatusHarga::Tervalidasi {
            return Err(SodViolation {
                reason: "entri harus berstatus TERVALIDASI sebelum dipublikasikan".into(),
                audit_hasil: "DITOLAK",
            });
        }
        if self.pencatat_id == publisher_id {
            return Err(SodViolation {
                reason: "pelanggaran SoD: pencatat tidak boleh mempublikasikan entrinya sendiri".into(),
                audit_hasil: "DITOLAK",
            });
        }
        if self.validator_id == Some(publisher_id) {
            return Err(SodViolation {
                reason: "pelanggaran SoD: validator tidak boleh mempublikasikan entri yang sama".into(),
                audit_hasil: "DITOLAK",
            });
        }
        self.status = StatusHarga::Dipublikasi;
        self.penerbit_id = Some(publisher_id);
        self.versi += 1;
        Ok(())
    }
}

pub trait DashboardRefreshTrigger: Send + Sync {
    fn trigger_refresh(&self, reason: &str);
}

pub trait HargaRepo: Send + Sync {
    fn get_by_id(&self, id: Uuid) -> Result<Option<EntriHarga>, KernelError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry(pencatat: Uuid) -> EntriHarga {
        EntriHarga {
            id: Uuid::new_v4(),
            wilayah_kode: "1171".into(),
            pasar_kode: "PSR-01".into(),
            komoditas_kode: "BRS-01".into(),
            harga: Rupiah::new(14_500).unwrap(),
            versi: 1,
            status: StatusHarga::MenungguValidasi,
            pencatat_id: pencatat,
            validator_id: None,
            penerbit_id: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn three_role_sod_requires_three_distinct_users_and_marks_audit_ditolak() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let c = Uuid::new_v4();
        let mut e = sample_entry(a);

        // Recorder cannot validate own entry.
        let err = e.validate_by(a).unwrap_err();
        assert_eq!(err.audit_hasil, "DITOLAK");

        // User B validates.
        e.validate_by(b).unwrap();
        assert_eq!(e.status, StatusHarga::Tervalidasi);

        // Neither recorder A nor validator B may publish.
        assert_eq!(e.publish_by(a).unwrap_err().audit_hasil, "DITOLAK");
        assert_eq!(e.publish_by(b).unwrap_err().audit_hasil, "DITOLAK");

        // User C publishes.
        e.publish_by(c).unwrap();
        assert_eq!(e.status, StatusHarga::Dipublikasi);
        assert_eq!(e.versi, 3);
    }

    #[test]
    fn role_scope_fails_closed() {
        let scope = CakupanPeran {
            semua_wilayah: false,
            wilayah_kode: vec!["1171".into()],
            semua_komoditas: false,
            komoditas_kode: vec!["BRS-01".into()],
        };
        assert!(scope.allows("1171", "BRS-01"));
        assert!(!scope.allows("1174", "BRS-01"));
        assert!(!scope.allows("1171", "CBR-01"));
    }
}
