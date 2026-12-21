//! Filter of the operational dashboard: one regency, one commodity and a range of Aceh calendar days.

use chrono::{Duration, NaiveDate};

/// Trend shown when no range is given.
pub const HARI_TREN_BAWAAN: i64 = 14;
/// Longest range, and how far back the dashboard reads.
pub const HARI_RIWAYAT: i64 = 90;

/// Query as the web sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Permintaan {
    pub kabupaten_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub dari: Option<String>,
    pub sampai: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saringan {
    pub kabupaten_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub dari: NaiveDate,
    pub sampai: NaiveDate,
    /// A range was asked for, so the last price may not be older than `dari`.
    pub periode: bool,
}

fn isi(nilai: &Option<String>) -> Option<&str> {
    nilai.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

fn tanggal(nama: &str, nilai: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(nilai, "%Y-%m-%d").map_err(|_| format!("{nama} harus berformat YYYY-MM-DD"))
}

impl Saringan {
    /// Checked filter, or the reason to refuse it. `hari_ini` is the day in Aceh.
    pub fn baca(minta: &Permintaan, hari_ini: NaiveDate) -> Result<Self, String> {
        let kabupaten_kode = isi(&minta.kabupaten_kode).map(str::to_string);
        if kabupaten_kode.as_deref().is_some_and(|k| k.len() != 4 || !k.bytes().all(|b| b.is_ascii_digit())) {
            return Err("kabupaten_kode harus 4 digit kode BPS kabupaten/kota, mis. 1171".into());
        }
        let komoditas_kode = isi(&minta.komoditas_kode).map(str::to_string);
        if komoditas_kode.as_deref().is_some_and(|k| k.len() > 30 || !k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            return Err("komoditas_kode hanya boleh huruf, angka, dan tanda hubung, mis. CBM-KRT".into());
        }
        let awal_riwayat = hari_ini - Duration::days(HARI_RIWAYAT - 1);
        let sampai = isi(&minta.sampai).map(|v| tanggal("sampai", v)).transpose()?;
        let dari = isi(&minta.dari).map(|v| tanggal("dari", v)).transpose()?;
        let periode = dari.is_some() || sampai.is_some();
        let sampai = sampai.unwrap_or(hari_ini);
        if sampai > hari_ini {
            return Err(format!("sampai tidak boleh setelah hari ini ({hari_ini}, waktu Aceh)"));
        }
        if dari.unwrap_or(sampai) > sampai {
            return Err("dari tidak boleh setelah sampai".into());
        }
        if dari.unwrap_or(sampai) < awal_riwayat {
            return Err(format!("hanya {HARI_RIWAYAT} hari terakhir yang tersedia (sejak {awal_riwayat})"));
        }
        let dari = dari.unwrap_or_else(|| (sampai - Duration::days(HARI_TREN_BAWAAN - 1)).max(awal_riwayat));
        Ok(Self { kabupaten_kode, komoditas_kode, dari, sampai, periode })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minta(dari: &str, sampai: &str) -> Permintaan {
        Permintaan { dari: Some(dari.into()), sampai: Some(sampai.into()), ..Permintaan::default() }
    }

    #[test]
    fn blank_filter_is_the_last_two_weeks_and_bad_ranges_are_refused() {
        let hari = NaiveDate::from_ymd_opt(2026, 12, 21).unwrap();
        let s = Saringan::baca(&Permintaan { kabupaten_kode: Some(" ".into()), ..Permintaan::default() }, hari).unwrap();
        assert_eq!((s.dari.to_string().as_str(), s.sampai, s.periode, s.kabupaten_kode), ("2026-12-08", hari, false, None));
        let s = Saringan::baca(&minta("2026-12-01", "2026-12-10"), hari).unwrap();
        assert!(s.periode && s.dari.to_string() == "2026-12-01");
        // The oldest day still gives a (shorter) trend.
        assert_eq!(Saringan::baca(&minta("", "2026-09-23"), hari).unwrap().dari.to_string(), "2026-09-23");
        for (dari, sampai) in [("", "2026-12-22"), ("2026-12-11", "2026-12-10"), ("2026-09-22", ""), ("besok", ""), ("", "2026-13-01")] {
            assert!(Saringan::baca(&minta(dari, sampai), hari).is_err(), "{dari}..{sampai}");
        }
        for kab in ["11", "11a1", "117101"] {
            let p = Permintaan { kabupaten_kode: Some(kab.into()), ..Permintaan::default() };
            assert!(Saringan::baca(&p, hari).is_err(), "{kab}");
        }
    }
}
