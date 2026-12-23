//! Refusals of the calendar with a code the web can act on.

use std::fmt;

use kernel::KernelError;

#[derive(Debug, Clone, PartialEq)]
pub enum Galat {
    /// Someone else changed the row first.
    VersiBasi,
    Duplikat(String),
    FaseTumpangTindih(String),
    Dirujuk(String),
    /// The action does not apply in this state.
    Status(String),
    /// The proposer may not decide on their own proposal.
    Pengaju,
    RegulasiWajib,
    Lain(KernelError),
}

impl Galat {
    /// HTTP status and code; `None` for a plain kernel error.
    pub fn kode(&self) -> Option<(u16, &'static str)> {
        match self {
            Self::VersiBasi => Some((409, "KALENDER_VERSI_BASI")),
            Self::Duplikat(_) => Some((409, "KALENDER_DUPLIKAT")),
            Self::FaseTumpangTindih(_) => Some((409, "KALENDER_FASE_TUMPANG_TINDIH")),
            Self::Dirujuk(_) => Some((409, "KALENDER_DIRUJUK")),
            Self::Status(_) => Some((409, "KALENDER_STATUS")),
            Self::Pengaju => Some((403, "KALENDER_PENGAJU")),
            Self::RegulasiWajib => Some((400, "KALENDER_REGULASI_WAJIB")),
            Self::Lain(_) => None,
        }
    }
}

impl fmt::Display for Galat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::VersiBasi => {
                f.write_str("Data sudah diubah pengguna lain. Muat ulang, lalu ulangi perubahan.")
            }
            Self::Duplikat(m) | Self::FaseTumpangTindih(m) | Self::Dirujuk(m) | Self::Status(m) => {
                f.write_str(m)
            }
            Self::Pengaju => f.write_str("Pengaju tidak boleh memutuskan usulannya sendiri."),
            Self::RegulasiWajib => f.write_str(
                "Libur nasional, cuti bersama, dan libur daerah wajib punya dasar hukum sebelum disetujui.",
            ),
            Self::Lain(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Galat {}

impl From<KernelError> for Galat {
    fn from(e: KernelError) -> Self {
        Self::Lain(e)
    }
}
