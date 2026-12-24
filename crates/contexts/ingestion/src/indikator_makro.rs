//! Figures of the indicator catalogue (`/v1/indikator`) and the executive macro summary
//! (`/v1/dashboard/eksekutif/makro`): change against the previous period, the headline region, and the province
//! figure BPS does not publish (PDRB as the sum of the regencies, growth from the summed constant-price PDRB).

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use serde::Serialize;

/// Catalogue groups in the order the executive summary shows them, with their titles.
pub const KATEGORI: [(&str, &str); 7] = [
    ("INFLASI_HARGA", "Inflasi & harga"),
    ("PERTANIAN", "Pertanian & pangan"),
    ("KETENAGAKERJAAN", "Ketenagakerjaan & upah"),
    ("EKONOMI_REGIONAL", "Ekonomi regional"),
    ("KONSUMSI", "Konsumsi rumah tangga"),
    ("SEKTOR_PRIMER", "Sektor primer"),
    ("LAINNYA", "Lainnya"),
];

/// BPS WebAPI keys in the order the executive summary lists them within a group.
pub const URUTAN_BPS: [&str; 19] = [
    "inflasi_mtm",
    "inflasi_yoy",
    "inflasi_ytd",
    "ihk",
    "ihk_150",
    "inflasi_mtm_kota",
    "inflasi_tahunan_kota",
    "ntp",
    "produksi_padi",
    "upah_buruh",
    "tpt",
    "tpak",
    "pdrb_adhb",
    "pdrb_adhk",
    "pertumbuhan_ekonomi",
    "pengeluaran_per_kapita",
    "pengeluaran_makanan",
    "produksi_kayu",
    "produksi_perikanan",
];

/// Position of a BPS key in [`URUTAN_BPS`]; unknown keys go last.
pub fn urutan_kunci_bps(kunci: &str) -> usize {
    URUTAN_BPS.iter().position(|k| *k == kunci).unwrap_or(URUTAN_BPS.len())
}

/// Keys left out of the executive summary. `ihk_150` (the national 150-city table) has no Aceh province row, so its
/// headline would be the national index; `ihk` already shows Aceh, its IHK cities and that national figure.
/// The city tables have a tab of their own.
pub const BUKAN_EKSEKUTIF: [&str; 3] = ["ihk_150", "inflasi_mtm_kota", "inflasi_tahunan_kota"];

/// Whether a BPS key is shown in the executive summary's macro tab.
pub fn tampil_di_eksekutif(kunci: &str) -> bool {
    !BUKAN_EKSEKUTIF.contains(&kunci)
}

/// Position of a group in [`KATEGORI`]; unknown groups go last.
pub fn urutan_kategori(kategori: &str) -> usize {
    KATEGORI.iter().position(|(k, _)| *k == kategori).unwrap_or(KATEGORI.len())
}

/// Province code of Aceh.
pub const KODE_PROVINSI: &str = "11";
/// Code BPS uses for Indonesia.
pub const KODE_NASIONAL: &str = "0000";

/// `11xx`: a regency or city of Aceh.
pub fn kabkota_aceh(kode: &str) -> bool {
    kode.len() == 4 && kode.starts_with(KODE_PROVINSI) && kode.bytes().all(|b| b.is_ascii_digit())
}

/// Name of a region: `Indonesia`, `Provinsi Aceh`, or the regency name of the master table (`peta`, by code).
pub fn nama_wilayah(kode: &str, peta: &BTreeMap<String, String>) -> String {
    match kode {
        KODE_NASIONAL => "Indonesia".into(),
        KODE_PROVINSI | "1100" => "Provinsi Aceh".into(),
        _ => peta.get(kode).cloned().unwrap_or_else(|| kode.to_string()),
    }
}

/// How a change is expressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JenisPerubahan {
    /// Difference in percentage points (figures in `persen`).
    Poin,
    /// Change in percent of the previous figure.
    Persen,
}

/// Rounded to two decimals.
pub fn bulat2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Change of `nilai` against `sebelumnya`: points for a percentage, percent otherwise (none from zero).
pub fn perubahan(satuan: &str, nilai: f64, sebelumnya: f64) -> Option<(f64, JenisPerubahan)> {
    if !nilai.is_finite() || !sebelumnya.is_finite() {
        return None;
    }
    if satuan.trim().eq_ignore_ascii_case("persen") {
        return Some((bulat2(nilai - sebelumnya), JenisPerubahan::Poin));
    }
    (sebelumnya != 0.0).then(|| (bulat2((nilai - sebelumnya) / sebelumnya.abs() * 100.0), JenisPerubahan::Persen))
}

/// One stored observation.
#[derive(Debug, Clone, PartialEq)]
pub struct Titik {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub nilai: f64,
}

/// Region of the headline figure: the province when it has one, otherwise the smallest code.
pub fn wilayah_utama<'a>(kode: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut terkecil: Option<&str> = None;
    for k in kode {
        if k == KODE_PROVINSI {
            return Some(k.to_string());
        }
        if terkecil.is_none_or(|t| k < t) {
            terkecil = Some(k);
        }
    }
    terkecil.map(str::to_string)
}

/// Series of one region, oldest first.
pub fn seri_wilayah(titik: &[Titik], kode: &str) -> Vec<(NaiveDate, f64)> {
    let mut seri: Vec<(NaiveDate, f64)> =
        titik.iter().filter(|t| t.wilayah_kode == kode).map(|t| (t.periode, t.nilai)).collect();
    seri.sort_by_key(|(p, _)| *p);
    seri
}

/// Sum of the regencies per period, only for periods where every regency that ever reported has a figure;
/// oldest first, with the number of regencies summed.
pub fn jumlah_kabkota(titik: &[Titik]) -> (Vec<(NaiveDate, f64)>, usize) {
    let mut per: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
    for t in titik.iter().filter(|t| kabkota_aceh(&t.wilayah_kode)) {
        let e = per.entry(t.periode).or_default();
        e.0 += t.nilai;
        e.1 += 1;
    }
    let lengkap = per.values().map(|(_, n)| *n).max().unwrap_or(0);
    let seri = per.into_iter().filter(|(_, (_, n))| *n == lengkap).map(|(p, (jumlah, _))| (p, jumlah)).collect();
    (seri, lengkap)
}

/// Year-on-year growth in percent of an annual series, for each year whose previous year is in it.
pub fn pertumbuhan_tahunan(seri: &[(NaiveDate, f64)]) -> Vec<(NaiveDate, f64)> {
    seri.windows(2)
        .filter_map(|w| {
            let ((p0, v0), (p1, v1)) = (w[0], w[1]);
            (p1.year() - p0.year() == 1 && v0 != 0.0).then(|| (p1, bulat2((v1 / v0 - 1.0) * 100.0)))
        })
        .collect()
}

/// How the headline figure of a province was obtained when BPS publishes no province row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Agregat {
    /// Sum of the regencies (PDRB at current or constant prices).
    JumlahKabkota,
    /// Growth computed from the summed constant-price PDRB.
    DihitungDariAdhk,
}

/// Headline series of one indicator for the executive summary.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriUtama {
    pub wilayah_kode: String,
    pub agregat: Option<Agregat>,
    /// Oldest first.
    pub seri: Vec<(NaiveDate, f64)>,
    /// Regencies summed, when the figure is a sum.
    pub jumlah_kabkota: usize,
}

/// Headline series of indicator `kunci`. Without a province row, PDRB (`pdrb_adhb`, `pdrb_adhk`) is the sum of the
/// regencies and growth (`pertumbuhan_ekonomi`) is computed from the summed constant-price PDRB (`adhk`, the points of
/// `pdrb_adhk`); any other indicator uses its first region.
pub fn seri_utama(kunci: &str, titik: &[Titik], adhk: &[Titik]) -> Option<SeriUtama> {
    let ada = |kode: &str| titik.iter().any(|t| t.wilayah_kode == kode);
    let ada_kabkota = titik.iter().any(|t| kabkota_aceh(&t.wilayah_kode));
    if ada(KODE_PROVINSI) {
        return Some(SeriUtama {
            wilayah_kode: KODE_PROVINSI.into(),
            agregat: None,
            seri: seri_wilayah(titik, KODE_PROVINSI),
            jumlah_kabkota: 0,
        });
    }
    if matches!(kunci, "pdrb_adhb" | "pdrb_adhk") && ada_kabkota {
        let (seri, jumlah) = jumlah_kabkota(titik);
        if !seri.is_empty() {
            return Some(SeriUtama {
                wilayah_kode: KODE_PROVINSI.into(),
                agregat: Some(Agregat::JumlahKabkota),
                seri,
                jumlah_kabkota: jumlah,
            });
        }
    }
    if kunci == "pertumbuhan_ekonomi" {
        let (dasar, jumlah) = if adhk.iter().any(|t| t.wilayah_kode == KODE_PROVINSI) {
            (seri_wilayah(adhk, KODE_PROVINSI), 0)
        } else {
            jumlah_kabkota(adhk)
        };
        let seri = pertumbuhan_tahunan(&dasar);
        if !seri.is_empty() {
            return Some(SeriUtama {
                wilayah_kode: KODE_PROVINSI.into(),
                agregat: Some(Agregat::DihitungDariAdhk),
                seri,
                jumlah_kabkota: jumlah,
            });
        }
    }
    let kode = wilayah_utama(titik.iter().map(|t| t.wilayah_kode.as_str()))?;
    Some(SeriUtama { seri: seri_wilayah(titik, &kode), wilayah_kode: kode, agregat: None, jumlah_kabkota: 0 })
}

/// Newest figure of every regency (each at its own newest period), highest first.
pub fn per_kabkota(titik: &[Titik]) -> Vec<Titik> {
    let mut terbaru: BTreeMap<&str, &Titik> = BTreeMap::new();
    for t in titik.iter().filter(|t| kabkota_aceh(&t.wilayah_kode)) {
        match terbaru.get(t.wilayah_kode.as_str()) {
            Some(lama) if lama.periode >= t.periode => {}
            _ => {
                terbaru.insert(t.wilayah_kode.as_str(), t);
            }
        }
    }
    let mut out: Vec<Titik> = terbaru.into_values().cloned().collect();
    out.sort_by(|a, b| b.nilai.total_cmp(&a.nilai).then_with(|| a.wilayah_kode.cmp(&b.wilayah_kode)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executive_summary_skips_the_national_150_city_table() {
        assert!(!tampil_di_eksekutif("ihk_150"));
        assert!(tampil_di_eksekutif("ihk"));
        assert!(tampil_di_eksekutif("ntp"));
    }

    fn d(y: i32, m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, 1).unwrap()
    }

    fn t(kode: &str, periode: NaiveDate, nilai: f64) -> Titik {
        Titik { wilayah_kode: kode.into(), periode, nilai }
    }

    #[test]
    fn a_percentage_changes_in_points_anything_else_in_percent() {
        assert_eq!(perubahan("persen", 0.31, 0.2), Some((0.11, JenisPerubahan::Poin)));
        assert_eq!(perubahan("indeks", 128.92, 128.9), Some((0.02, JenisPerubahan::Persen)));
        assert_eq!(perubahan("miliar Rp", 90.0, 100.0), Some((-10.0, JenisPerubahan::Persen)));
        assert_eq!(perubahan("ton", 5.0, 0.0), None);
        assert_eq!(perubahan("ton", f64::NAN, 1.0), None);
        assert_eq!(serde_json::to_value(JenisPerubahan::Poin).unwrap(), serde_json::json!("POIN"));
        assert_eq!(serde_json::to_value(Agregat::DihitungDariAdhk).unwrap(), serde_json::json!("DIHITUNG_DARI_ADHK"));
    }

    #[test]
    fn regions_are_named_and_the_province_leads() {
        let peta = BTreeMap::from([("1171".to_string(), "Kota Banda Aceh".to_string())]);
        assert_eq!(nama_wilayah("0000", &peta), "Indonesia");
        assert_eq!(nama_wilayah("11", &peta), "Provinsi Aceh");
        assert_eq!(nama_wilayah("1171", &peta), "Kota Banda Aceh");
        assert_eq!(nama_wilayah("1199", &peta), "1199");
        assert_eq!(wilayah_utama(["1171", "11", "0000"]).as_deref(), Some("11"));
        assert_eq!(wilayah_utama(["1171", "0000", "1106"]).as_deref(), Some("0000"));
        assert_eq!(wilayah_utama([]), None);
        assert!(kabkota_aceh("1171") && !kabkota_aceh("11") && !kabkota_aceh("1271") && !kabkota_aceh("11a1"));
        assert_eq!(urutan_kategori("PERTANIAN"), 1);
        assert_eq!(urutan_kategori("X"), KATEGORI.len());
    }

    #[test]
    fn pdrb_of_the_province_is_the_sum_of_complete_regency_years() {
        let pdrb = [
            t("1101", d(2023, 1), 10.0),
            t("1171", d(2023, 1), 30.0),
            t("1101", d(2024, 1), 11.0),
            t("1171", d(2024, 1), 33.0),
            // 2025 lacks Banda Aceh: not a province total yet.
            t("1101", d(2025, 1), 12.0),
            t("0000", d(2024, 1), 999.0),
        ];
        let s = seri_utama("pdrb_adhk", &pdrb, &pdrb).unwrap();
        assert_eq!(s.agregat, Some(Agregat::JumlahKabkota));
        assert_eq!((s.wilayah_kode.as_str(), s.jumlah_kabkota), ("11", 2));
        assert_eq!(s.seri, [(d(2023, 1), 40.0), (d(2024, 1), 44.0)]);

        let tumbuh = seri_utama("pertumbuhan_ekonomi", &[t("1101", d(2024, 1), 4.2)], &pdrb).unwrap();
        assert_eq!(tumbuh.agregat, Some(Agregat::DihitungDariAdhk));
        assert_eq!(tumbuh.seri, [(d(2024, 1), 10.0)]);

        // A province row is used as published.
        let resmi = [t("11", d(2024, 1), 4.6), t("1171", d(2024, 1), 5.1)];
        let s = seri_utama("pertumbuhan_ekonomi", &resmi, &pdrb).unwrap();
        assert_eq!((s.agregat, s.seri.clone()), (None, vec![(d(2024, 1), 4.6)]));
        // Any other indicator without a province row uses its first region.
        let ihk150 = [t("1171", d(2026, 11), 109.0), t("0000", d(2026, 11), 108.0)];
        let s = seri_utama("ihk_150", &ihk150, &[]).unwrap();
        assert_eq!((s.wilayah_kode.as_str(), s.agregat), ("0000", None));
        assert!(seri_utama("ntp", &[], &[]).is_none());
    }

    #[test]
    fn growth_needs_consecutive_years() {
        let seri = [(d(2021, 1), 100.0), (d(2022, 1), 104.0), (d(2024, 1), 110.0), (d(2025, 1), 115.5)];
        assert_eq!(pertumbuhan_tahunan(&seri), [(d(2022, 1), 4.0), (d(2025, 1), 5.0)]);
    }

    #[test]
    fn every_regency_shows_its_newest_figure_highest_first() {
        let titik = [
            t("1171", d(2024, 1), 4.0),
            t("1171", d(2025, 1), 4.34),
            t("1101", d(2025, 1), 5.1),
            t("1106", d(2024, 1), 3.0),
            t("11", d(2025, 1), 4.5),
        ];
        let got: Vec<_> = per_kabkota(&titik).into_iter().map(|t| (t.wilayah_kode, t.nilai)).collect();
        assert_eq!(got, [("1101".to_string(), 5.1), ("1171".to_string(), 4.34), ("1106".to_string(), 3.0)]);
    }
}
