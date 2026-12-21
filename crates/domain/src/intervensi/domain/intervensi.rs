//! Intervention kanban rules (exact 16-stage catalog, optimistic locking, SoD approval).

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TahapDef {
    pub siklus: &'static str,
    pub kode: &'static str,
    pub urutan: u8,
    pub izin_dibutuhkan: &'static str,
}

pub const TAHAP_CATALOG: &[TahapDef] = &[
    TahapDef { siklus: "normal", kode: "n-pantau", urutan: 1, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "normal", kode: "n-verifikasi", urutan: 2, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "normal", kode: "n-jadwal", urutan: 3, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "normal", kode: "n-agregasi", urutan: 4, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "normal", kode: "n-selesai", urutan: 5, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "tekanan", kode: "t-ews", urutan: 1, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "tekanan", kode: "t-verifikasi", urutan: 2, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "tekanan", kode: "t-petakan", urutan: 3, izin_dibutuhkan: "intervensi.setujui" },
    TahapDef { siklus: "tekanan", kode: "t-logistik", urutan: 4, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "tekanan", kode: "t-fiskal", urutan: 5, izin_dibutuhkan: "intervensi.setujui_fiskal" },
    TahapDef { siklus: "tekanan", kode: "t-selesai", urutan: 6, izin_dibutuhkan: "intervensi.setujui" },
    TahapDef { siklus: "surplus", kode: "s-deteksi", urutan: 1, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "surplus", kode: "s-coldstorage", urutan: 2, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "surplus", kode: "s-olahan", urutan: 3, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "surplus", kode: "s-ekspansi", urutan: 4, izin_dibutuhkan: "intervensi.kelola" },
    TahapDef { siklus: "surplus", kode: "s-selesai", urutan: 5, izin_dibutuhkan: "intervensi.setujui" },
];

pub fn find_tahap(kode: &str) -> Option<&'static TahapDef> {
    TAHAP_CATALOG.iter().find(|t| t.kode == kode)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KartuIntervensi {
    pub id: Uuid,
    pub siklus: String,
    pub tahap_kode: String,
    pub wilayah_kode: String,
    pub versi: i32,
    pub ews_alert_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

impl KartuIntervensi {
    pub fn ensure_can_move(
        &self,
        expected_version: i32,
        target_kode: &str,
        caller_perms: &[String],
    ) -> Result<&'static TahapDef, KernelError> {
        if self.versi != expected_version {
            return Err(KernelError::Conflict(format!(
                "konflik versi kanban: diharapkan {expected_version}, saat ini {}",
                self.versi
            )));
        }
        let target = find_tahap(target_kode).ok_or_else(|| {
            KernelError::Validation(format!("tahap tujuan tidak dikenal: '{target_kode}'"))
        })?;
        if target.siklus != self.siklus {
            return Err(KernelError::Conflict(format!(
                "tahap '{target_kode}' berada di siklus '{}', bukan '{}'",
                target.siklus, self.siklus
            )));
        }
        if !caller_perms.iter().any(|p| p == target.izin_dibutuhkan) {
            return Err(KernelError::Forbidden(format!(
                "pindah ke tahap '{target_kode}' memerlukan izin '{}'",
                target.izin_dibutuhkan
            )));
        }
        Ok(target)
    }
}

pub fn ensure_approval_sod(pengaju_id: Uuid, pemutus_id: Uuid) -> Result<(), KernelError> {
    if pengaju_id == pemutus_id {
        return Err(KernelError::Forbidden(
            "pelanggaran SoD: pengaju tidak boleh memutus persetujuannya sendiri".into(),
        ));
    }
    Ok(())
}
