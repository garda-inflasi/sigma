//! States of an event: DRAF → DIAJUKAN → DISETUJUI or DITOLAK, and DISETUJUI → DIARSIPKAN.
//!
//! An approved row is never overwritten: changing it makes a revision (a new DRAF pointing at it), and approving
//! the revision archives the old row, so an ML cycle that used it can still be explained.

use uuid::Uuid;

use crate::galat::Galat;
use crate::isian::Isian;
use crate::{STATUS, WAJIB_REGULASI};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aksi {
    Ubah,
    Ajukan,
    Setujui,
    Tolak,
    Hapus,
}

impl Aksi {
    fn nama(self) -> &'static str {
        match self {
            Self::Ubah => "diubah",
            Self::Ajukan => "diajukan",
            Self::Setujui => "disetujui",
            Self::Tolak => "ditolak",
            Self::Hapus => "dihapus atau diarsipkan",
        }
    }
}

/// Whether an action applies to a row in this state.
pub fn periksa_aksi(aksi: Aksi, status: &str) -> Result<(), Galat> {
    let boleh: &[&str] = match aksi {
        Aksi::Ubah => &["DRAF", "DITOLAK", "DISETUJUI"],
        Aksi::Ajukan => &["DRAF"],
        Aksi::Setujui | Aksi::Tolak => &["DIAJUKAN"],
        Aksi::Hapus => &["DRAF", "DITOLAK", "DISETUJUI"],
    };
    if boleh.contains(&status) {
        return Ok(());
    }
    debug_assert!(STATUS.contains(&status));
    let saran = match (aksi, status) {
        (Aksi::Ubah | Aksi::Hapus, "DIAJUKAN") => " Minta penyetuju menolaknya dulu bila perlu diperbaiki.",
        _ => "",
    };
    Err(Galat::Status(format!(
        "Peristiwa berstatus {status} tidak dapat {}.{saran}",
        aksi.nama()
    )))
}

/// Four-eyes rule, also for administrators: whoever submitted a proposal may not decide on it.
pub fn periksa_pemutus(diajukan_oleh: Option<Uuid>, pemutus: Uuid) -> Result<(), Galat> {
    if diajukan_oleh == Some(pemutus) {
        return Err(Galat::Pengaju);
    }
    Ok(())
}

/// What must be true of the content before it is approved.
pub fn periksa_siap_setuju(isi: &Isian) -> Result<(), Galat> {
    if WAJIB_REGULASI.contains(&isi.kategori.as_str()) && isi.regulasi_id.is_none() {
        return Err(Galat::RegulasiWajib);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_submitted_row_can_be_decided() {
        assert!(periksa_aksi(Aksi::Setujui, "DIAJUKAN").is_ok());
        for s in ["DRAF", "DISETUJUI", "DITOLAK", "DIARSIPKAN"] {
            assert_eq!(periksa_aksi(Aksi::Setujui, s).unwrap_err().kode().unwrap().0, 409);
        }
        assert!(periksa_aksi(Aksi::Ubah, "DISETUJUI").is_ok());
        assert!(periksa_aksi(Aksi::Ubah, "DIAJUKAN").is_err());
        assert!(periksa_aksi(Aksi::Hapus, "DIARSIPKAN").is_err());
    }

    #[test]
    fn proposer_cannot_decide() {
        let a = Uuid::from_u128(1);
        assert_eq!(periksa_pemutus(Some(a), a), Err(Galat::Pengaju));
        assert!(periksa_pemutus(Some(a), Uuid::from_u128(2)).is_ok());
    }
}
