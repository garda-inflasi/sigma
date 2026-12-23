//! Kalender Aceh as the models read it: approved events and disaster phases, each with the day the public knew it.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Series of the calendar the features name. The same event keeps its series code across years.
pub mod seri {
    pub const RAMADAN: &str = "RAMADAN";
    pub const IDULFITRI: &str = "IDULFITRI";
    pub const IDULADHA: &str = "IDULADHA";
    pub const NATAL: &str = "NATAL";
    pub const TAHUN_BARU: &str = "TAHUN_BARU";
    pub const KENDURI_MAULID: &str = "KENDURI_MAULID";
    /// Prefix of the three meugang series.
    pub const MEUGANG: &str = "MEUGANG_";
}

/// One approved event that is not a disaster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarEvent {
    pub seri: String,
    pub nama: String,
    pub kategori: String,
    pub hari_libur: bool,
    pub mulai: NaiveDate,
    pub selesai: NaiveDate,
    /// First day the date was public; a model at day `t` only sees events with `diketahui <= t`.
    pub diketahui: NaiveDate,
    /// Empty: the whole province.
    pub kabupaten: Vec<String>,
    /// Empty: every commodity.
    pub komoditas: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DisasterStage {
    Selesai,
    Siaga,
    RehabRekon,
    TransisiPemulihan,
    TanggapDarurat,
}

impl DisasterStage {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "SELESAI" => Self::Selesai,
            "SIAGA" => Self::Siaga,
            "REHAB_REKON" => Self::RehabRekon,
            "TRANSISI_PEMULIHAN" => Self::TransisiPemulihan,
            "TANGGAP_DARURAT" => Self::TanggapDarurat,
            _ => return None,
        })
    }

    /// 0 (over) to 1 (emergency response).
    pub fn weight(self) -> f64 {
        match self {
            Self::Selesai => 0.0,
            Self::Siaga | Self::RehabRekon => 0.25,
            Self::TransisiPemulihan => 0.5,
            Self::TanggapDarurat => 1.0,
        }
    }
}

/// One phase of an approved disaster in one regency. An extension is a row of its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisasterPhase {
    pub bencana: String,
    pub bencana_mulai: NaiveDate,
    pub kabupaten: String,
    pub fase: DisasterStage,
    pub mulai: NaiveDate,
    pub selesai: Option<NaiveDate>,
    pub diketahui: NaiveDate,
}

/// Where a snapshot came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalendarSource {
    Basisdata,
    /// The database could not be read; the last snapshot this worker read is used.
    SalinanTerakhir,
    #[default]
    Kosong,
}

/// The calendar one cycle uses, with the version and hash it records.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CalendarSnapshot {
    pub events: Vec<CalendarEvent>,
    pub phases: Vec<DisasterPhase>,
    pub versi: Option<i64>,
    pub hash: Option<String>,
    pub sumber: CalendarSource,
    pub peringatan: Option<String>,
}
