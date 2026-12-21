//! Pure price invariants & single source of truth 3-role SoD rule (migration `000128`).

use chrono::{DateTime, Utc};
use kernel::Rupiah;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusHarga {
    Draf,
    Diajukan,
    Divalidasi,
    Dipublikasi,
    Ditolak,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BulkHargaAction {
    Validasi,
    Tolak,
    Publikasi,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntriHarga {
    pub id: Uuid,
    pub wilayah_kode: String,
    pub pasar_kode: String,
    pub komoditas_kode: String,
    /// Safe integer Rupiah (never `f64`).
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
    pub entri_id: i64,
    pub versi: i32,
    pub harga: Rupiah,
    pub status: StatusHarga,
    pub actor_id: Option<Uuid>,
    pub waktu: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineageNode {
    pub entri_id: i64,
    pub tahap: String,
    pub aktor_id: Option<Uuid>,
    pub waktu: DateTime<Utc>,
    pub catatan: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SodViolation {
    pub reason: String,
    /// Audit outcome MUST always be persisted as `DITOLAK`.
    pub audit_hasil: &'static str,
}

impl EntriHarga {
    /// Enforce 3-role SoD: validator MUST NOT be the recorder (`pencatat_id`).
    pub fn validate_by(&mut self, validator_id: Uuid) -> Result<(), SodViolation> {
        if self.status != StatusHarga::Diajukan {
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
        self.status = StatusHarga::Divalidasi;
        self.validator_id = Some(validator_id);
        self.versi += 1;
        Ok(())
    }

    /// Enforce 3-role SoD: publisher MUST NOT be the recorder OR validator.
    pub fn publish_by(&mut self, publisher_id: Uuid) -> Result<(), SodViolation> {
        if self.status != StatusHarga::Divalidasi {
            return Err(SodViolation {
                reason: "entri harus berstatus DIVALIDASI sebelum dipublikasikan".into(),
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
