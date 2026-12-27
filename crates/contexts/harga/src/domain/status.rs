//! State of a price entry, and the ids of the rows it is tied to.

use kernel::{Id, JenisId};

#[derive(Debug)]
pub enum JenisEntri {}

impl JenisId for JenisEntri {
    const NAMA: &'static str = "entri harga";
    type Nilai = i64;
}

#[derive(Debug)]
pub enum JenisTugas {}

impl JenisId for JenisTugas {
    const NAMA: &'static str = "tugas";
    type Nilai = i64;
}

pub type EntriId = Id<JenisEntri>;
pub type TugasId = Id<JenisTugas>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusEntri {
    Draf,
    Diajukan,
    Divalidasi,
    Dipublikasi,
    Ditolak,
    /// Another officer reported a different price; the owner still has to settle it.
    Konflik,
}

impl StatusEntri {
    pub const SEMUA: [Self; 6] = [
        Self::Draf,
        Self::Diajukan,
        Self::Divalidasi,
        Self::Dipublikasi,
        Self::Ditolak,
        Self::Konflik,
    ];

    pub fn nama(self) -> &'static str {
        match self {
            Self::Draf => "DRAF",
            Self::Diajukan => "DIAJUKAN",
            Self::Divalidasi => "DIVALIDASI",
            Self::Dipublikasi => "DIPUBLIKASI",
            Self::Ditolak => "DITOLAK",
            Self::Konflik => "KONFLIK",
        }
    }

    pub fn parse(teks: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|s| s.nama() == teks)
    }

    /// Whether a new price may be compared with an entry in this state.
    pub fn is_pembanding(self) -> bool {
        match self {
            Self::Diajukan | Self::Divalidasi | Self::Dipublikasi => true,
            Self::Draf | Self::Ditolak | Self::Konflik => false,
        }
    }
}
