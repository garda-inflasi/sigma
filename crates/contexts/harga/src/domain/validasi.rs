//! Automatic checks of a new price entry: deviation from history, plausible range, geofence and duplicates.
//!
//! Pure calculation; the caller supplies the context read from the database.

use serde::{Deserialize, Serialize};

use super::bentrok::RincianKonflik;

/// Producer price is estimated as this share of the consumer reference price.
pub const RASIO_PRODUSEN: f64 = 0.72;
pub const HARI_HISTORI: i64 = 30;
/// Two prices of the same market, commodity and type within this window can be a duplicate or a conflict.
pub const JENDELA_BENTROK_JAM: i64 = 3;
const MIN_SAMPEL_HISTORI: usize = 5;
const AMBANG_OUTLIER: f64 = 3.5;
const LANTAI_SEBARAN_PERSEN: f64 = 0.02;
const MAD_KE_SIGMA: f64 = 1.4826;
const RADIUS_BUMI_M: f64 = 6_371_000.0;
const SKALA_DEVIASI_PCT: f64 = 40.0;
const PENALTI_RENTANG: f64 = 0.5;
const PENALTI_GEOFENCE: f64 = 0.1;
const PENALTI_DUPLIKAT: f64 = 0.2;
const PENALTI_TANPA_LOKASI: f64 = 0.05;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FlagValidasi {
    pub di_luar_rentang: bool,
    pub outlier: bool,
    pub duplikat: bool,
    pub luar_geofence: bool,
    pub tanpa_lokasi: bool,
    pub bentrok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jarak_meter: Option<i64>,
    /// The phone reported a mocked location. Shown to the validator; it does not change the score.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lokasi_simulasi: bool,
    /// The officer has a photo that is still to be uploaded.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub foto_menyusul: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub konflik: Option<RincianKonflik>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KonteksValidasi {
    /// Plausible `(min, max)` for this commodity and regency.
    pub batas: Option<(i32, i32)>,
    pub pasar_lat: f64,
    pub pasar_lng: f64,
    pub radius_meter: i32,
    /// Reference price of the entry's own type (see [`acuan_tipe`]).
    pub harga_acuan: f64,
    /// Validated prices of the same regency, commodity and type in the last [`HARI_HISTORI`] days.
    pub histori: Vec<i32>,
    pub duplikat: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HasilValidasi {
    pub deviasi_pct: f64,
    pub skor_anomali: f64,
    pub dalam_geofence: bool,
    pub flag: FlagValidasi,
}

pub fn acuan_tipe(harga_acuan: i32, tipe: &str) -> f64 {
    let acuan = f64::from(harga_acuan);
    if tipe == "PRODUSEN" {
        (acuan * RASIO_PRODUSEN).round()
    } else {
        acuan
    }
}

fn median(nilai: &[f64]) -> f64 {
    let mut urut = nilai.to_vec();
    urut.sort_by(f64::total_cmp);
    let n = urut.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => urut[n / 2],
        _ => (urut[n / 2 - 1] + urut[n / 2]) / 2.0,
    }
}

/// Great-circle distance in metres.
pub fn jarak_meter(lat1: f64, lng1: f64, lat2: f64, lng2: f64) -> f64 {
    let (d_lat, d_lng) = ((lat2 - lat1).to_radians(), (lng2 - lng1).to_radians());
    let h = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lng / 2.0).sin().powi(2);
    2.0 * RADIUS_BUMI_M * h.sqrt().asin()
}

/// Median and robust z-score; without enough history the reference price is the median and z is 0.
fn banding(harga: f64, k: &KonteksValidasi) -> (f64, f64) {
    if k.histori.len() < MIN_SAMPEL_HISTORI {
        return (k.harga_acuan, 0.0);
    }
    let nilai: Vec<f64> = k.histori.iter().map(|h| f64::from(*h)).collect();
    let tengah = median(&nilai);
    let simpangan: Vec<f64> = nilai.iter().map(|v| (v - tengah).abs()).collect();
    let sebaran = (MAD_KE_SIGMA * median(&simpangan)).max(LANTAI_SEBARAN_PERSEN * tengah);
    (
        tengah,
        if sebaran > 0.0 {
            (harga - tengah) / sebaran
        } else {
            0.0
        },
    )
}

pub fn validasi(harga: i32, lokasi: Option<(f64, f64)>, k: &KonteksValidasi) -> HasilValidasi {
    let nilai = f64::from(harga);
    let (tengah, z) = banding(nilai, k);
    let deviasi_pct = if tengah > 0.0 {
        ((nilai - tengah) / tengah * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let jarak = lokasi.map(|(lat, lng)| jarak_meter(lat, lng, k.pasar_lat, k.pasar_lng));
    let flag = FlagValidasi {
        di_luar_rentang: k.batas.is_some_and(|(min, maks)| harga < min || harga > maks),
        outlier: z.abs() > AMBANG_OUTLIER,
        duplikat: k.duplikat,
        luar_geofence: jarak.is_some_and(|m| m > f64::from(k.radius_meter)),
        tanpa_lokasi: jarak.is_none(),
        bentrok: false,
        median: (tengah > 0.0).then(|| tengah.round() as i64),
        jarak_meter: jarak.map(|m| m.round() as i64),
        ..FlagValidasi::default()
    };
    let bobot = |aktif: bool, nilai: f64| if aktif { nilai } else { 0.0 };
    let skor = (deviasi_pct.abs() / SKALA_DEVIASI_PCT).max(z.abs() / (2.0 * AMBANG_OUTLIER))
        + bobot(flag.di_luar_rentang, PENALTI_RENTANG)
        + bobot(flag.luar_geofence, PENALTI_GEOFENCE)
        + bobot(flag.duplikat, PENALTI_DUPLIKAT)
        + bobot(flag.tanpa_lokasi, PENALTI_TANPA_LOKASI);
    HasilValidasi {
        deviasi_pct,
        skor_anomali: (skor.min(1.0) * 100.0).round() / 100.0,
        dalam_geofence: !flag.luar_geofence,
        flag,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn konteks() -> KonteksValidasi {
        KonteksValidasi {
            batas: Some((8_000, 20_000)),
            pasar_lat: 5.55,
            pasar_lng: 95.32,
            radius_meter: 300,
            harga_acuan: 14_000.0,
            histori: vec![13_800, 13_900, 14_000, 14_100, 14_200],
            duplikat: false,
        }
    }

    #[test]
    fn normal_price_inside_the_market_has_no_flag() {
        let h = validasi(14_100, Some((5.55, 95.32)), &konteks());
        assert_eq!(h.deviasi_pct, 0.7);
        assert!(h.dalam_geofence && h.skor_anomali < 0.1);
        assert_eq!(
            h.flag,
            FlagValidasi {
                median: Some(14_000),
                jarak_meter: Some(0),
                ..FlagValidasi::default()
            }
        );
    }

    #[test]
    fn extreme_price_far_away_is_flagged_and_capped_at_one() {
        let h = validasi(30_000, Some((5.60, 95.32)), &konteks());
        assert!(h.flag.di_luar_rentang && h.flag.outlier && h.flag.luar_geofence && !h.dalam_geofence);
        assert_eq!(h.skor_anomali, 1.0);
    }

    #[test]
    fn short_history_falls_back_to_the_reference_price() {
        let k = KonteksValidasi {
            histori: vec![50_000],
            ..konteks()
        };
        let h = validasi(15_400, None, &k);
        assert_eq!((h.deviasi_pct, h.flag.median), (10.0, Some(14_000)));
        assert!(h.flag.tanpa_lokasi && !h.flag.outlier && h.dalam_geofence);
        assert_eq!(acuan_tipe(10_000, "PRODUSEN"), 7_200.0);
    }
}
