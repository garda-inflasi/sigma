//! Reference data an officer takes along: markets, commodities and the usual price of last week.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const HARI_MEDIAN: i64 = 7;
/// A median counts only with this many validated prices behind it.
pub const MIN_SAMPEL: i64 = 3;
/// Price types as the `harga` context names them.
const TIPE: [&str; 2] = ["KONSUMEN", "PRODUSEN"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PasarAcuan {
    pub kode: String,
    pub nama: String,
    pub kabupaten_kode: String,
    pub lat: f64,
    pub lng: f64,
    pub radius_meter: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KomoditasAcuan {
    pub kode: String,
    pub nama: String,
    pub satuan: String,
    pub harga_acuan: i32,
}

/// Median of the validated prices of one commodity and type, in one market or, without `pasar_id`, in the regency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sampel {
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub pasar_id: Option<String>,
    pub tipe: String,
    pub median: f64,
    pub jumlah: i64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct BahanAcuan {
    /// Active ones only, like `komoditas`.
    pub pasar: Vec<PasarAcuan>,
    pub komoditas: Vec<KomoditasAcuan>,
    pub sampel: Vec<Sampel>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CakupanMedian {
    Pasar,
    Kabupaten,
}

impl CakupanMedian {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Pasar => "PASAR",
            Self::Kabupaten => "KABUPATEN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MedianAcuan {
    pub pasar_id: String,
    pub komoditas_kode: String,
    pub tipe: String,
    pub median: i64,
    pub jumlah: i64,
    pub cakupan: CakupanMedian,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Acuan {
    pub dibuat_pada: DateTime<Utc>,
    pub pasar: Vec<PasarAcuan>,
    pub komoditas: Vec<KomoditasAcuan>,
    pub median: Vec<MedianAcuan>,
    /// Medians of whole regencies, not rounded.
    pub kabupaten: Vec<Sampel>,
}

/// Whole rupiah, rounded like PostgreSQL rounds the median shown with a conflict.
pub fn bulatkan(median: f64) -> i64 {
    median.round_ties_even() as i64
}

impl Acuan {
    /// Per market its own median, or that of its regency when it has too few prices, or none at all.
    pub fn susun(bahan: BahanAcuan, dibuat_pada: DateTime<Utc>) -> Self {
        let BahanAcuan {
            pasar,
            komoditas,
            sampel,
        } = bahan;
        let cukup: Vec<Sampel> = sampel.into_iter().filter(|s| s.jumlah >= MIN_SAMPEL).collect();
        let kunci = |s: &Sampel| {
            let tempat = s.pasar_id.clone().ok_or_else(|| s.kabupaten_kode.clone());
            (tempat, s.komoditas_kode.clone(), s.tipe.clone())
        };
        let peta: HashMap<_, &Sampel> = cukup.iter().map(|s| (kunci(s), s)).collect();

        let mut median = Vec::new();
        for p in &pasar {
            for k in &komoditas {
                for tipe in TIPE {
                    let cari = |tempat| peta.get(&(tempat, k.kode.clone(), tipe.to_owned()));
                    let (s, cakupan) = match cari(Ok(p.kode.clone())) {
                        Some(s) => (s, CakupanMedian::Pasar),
                        None => match cari(Err(p.kabupaten_kode.clone())) {
                            Some(s) => (s, CakupanMedian::Kabupaten),
                            None => continue,
                        },
                    };
                    median.push(MedianAcuan {
                        pasar_id: p.kode.clone(),
                        komoditas_kode: k.kode.clone(),
                        tipe: tipe.to_owned(),
                        median: bulatkan(s.median),
                        jumlah: s.jumlah,
                        cakupan,
                    });
                }
            }
        }
        let kabupaten = cukup.into_iter().filter(|s| s.pasar_id.is_none()).collect();
        Self {
            dibuat_pada,
            pasar,
            komoditas,
            median,
            kabupaten,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_market_with_few_prices_borrows_the_median_of_its_regency() {
        let pasar = |kode: &str, kabupaten: &str| PasarAcuan {
            kode: kode.into(),
            nama: kode.into(),
            kabupaten_kode: kabupaten.into(),
            lat: 5.5,
            lng: 95.3,
            radius_meter: 400,
        };
        let sampel = |pasar: Option<&str>, kabupaten: &str, median, jumlah| Sampel {
            komoditas_kode: "K".into(),
            kabupaten_kode: kabupaten.into(),
            pasar_id: pasar.map(Into::into),
            tipe: "KONSUMEN".into(),
            median,
            jumlah,
        };
        let bahan = BahanAcuan {
            pasar: vec![pasar("A", "1171"), pasar("B", "1171"), pasar("C", "1172")],
            komoditas: vec![KomoditasAcuan {
                kode: "K".into(),
                nama: "K".into(),
                satuan: "kg".into(),
                harga_acuan: 1,
            }],
            sampel: vec![
                sampel(Some("A"), "1171", 100.5, 3),
                sampel(Some("B"), "1171", 900.0, 2),
                sampel(None, "1171", 301.5, 5),
                sampel(Some("C"), "1172", 700.0, 2),
                sampel(None, "1172", 700.0, 2),
            ],
        };
        let a = Acuan::susun(bahan, DateTime::UNIX_EPOCH);
        let median: Vec<_> = a
            .median
            .iter()
            .map(|m| (m.pasar_id.as_str(), m.median, m.jumlah, m.cakupan.nama()))
            .collect();
        assert_eq!(median, [("A", 100, 3, "PASAR"), ("B", 302, 5, "KABUPATEN")]);
        assert_eq!(a.kabupaten.len(), 1);
    }
}
