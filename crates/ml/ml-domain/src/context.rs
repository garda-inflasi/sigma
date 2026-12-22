//! Regional context read from the operational database for one cycle: the regency graph, road disruptions,
//! food balances and cold-storage stock. Plain data; loading lives in `ml-data`, feature logic in `ml-features`.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// One directed edge of the regency graph (`v_ketetanggaan_wilayah`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionEdge {
    pub asal: String,
    pub tujuan: String,
    /// `DARAT` or `LAUT`.
    pub jenis: String,
    pub jarak_km: f64,
    pub jam_tempuh: f64,
}

/// Severity of a road disruption.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DisruptionLevel {
    #[serde(rename = "TUTUP_TOTAL")]
    Closed,
    #[serde(rename = "TERHAMBAT")]
    Hindered,
}

impl DisruptionLevel {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "TUTUP_TOTAL" => Some(Self::Closed),
            "TERHAMBAT" => Some(Self::Hindered),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Closed => "TUTUP_TOTAL",
            Self::Hindered => "TERHAMBAT",
        }
    }

    /// Contribution to the disruption index of a regency.
    pub const fn severity(self) -> f64 {
        match self {
            Self::Closed => 1.0,
            Self::Hindered => 0.5,
        }
    }

    /// Multiplier on the weight of an edge touching a regency with this disruption.
    pub const fn edge_factor(self) -> f64 {
        match self {
            Self::Closed => 0.5,
            Self::Hindered => 0.75,
        }
    }
}

/// A road disruption (`gangguan_jalan`) with the days it was in force.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoadDisruption {
    pub kode: String,
    pub judul: String,
    pub jenis: String,
    pub tingkat: DisruptionLevel,
    pub kabupaten_kode: String,
    pub mulai: NaiveDate,
    /// Last day in force: the planned end, or the day it was closed; `None` while open-ended.
    pub selesai: Option<NaiveDate>,
    pub aktif: bool,
}

impl RoadDisruption {
    pub fn active_on(&self, day: NaiveDate) -> bool {
        self.mulai <= day && self.selesai.is_none_or(|end| day <= end)
    }
}

/// Monthly food balance of one commodity in one regency (`neraca_wilayah`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionBalance {
    /// Master commodity code (`public.komoditas`).
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub periode: NaiveDate,
    pub surplus_defisit_ton: f64,
    pub delta_harga_pct: f64,
    pub sumber: String,
}

/// Cold-storage stock still available for one commodity in one regency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColdStock {
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub volume_ton: f64,
    pub jumlah_fasilitas: u32,
}

/// Everything a cycle knows about the regions besides prices and weather.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RegionContext {
    pub edges: Vec<RegionEdge>,
    pub disruptions: Vec<RoadDisruption>,
    pub balances: Vec<RegionBalance>,
    pub cold_stock: Vec<ColdStock>,
    /// What could not be read, for the cycle summary.
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disruption_is_active_between_start_and_end() {
        let d = |day: u32| NaiveDate::from_ymd_opt(2026, 12, day).unwrap();
        let mut g = RoadDisruption {
            kode: "G1".into(),
            judul: "Longsor".into(),
            jenis: "LONGSOR".into(),
            tingkat: DisruptionLevel::Closed,
            kabupaten_kode: "1106".into(),
            mulai: d(10),
            selesai: Some(d(12)),
            aktif: false,
        };
        assert!(!g.active_on(d(9)) && g.active_on(d(10)) && g.active_on(d(12)) && !g.active_on(d(13)));
        g.selesai = None;
        assert!(g.active_on(d(30)));
        assert_eq!(
            DisruptionLevel::parse("TERHAMBAT"),
            Some(DisruptionLevel::Hindered)
        );
        assert_eq!(DisruptionLevel::Closed.edge_factor(), 0.5);
    }
}
