//! Monthly and annual inflation of the province, the BPS inflation cities of Aceh and the nation, from the figures the
//! crawler keeps in `indikator_makro`.
//!
//! A rate BPS published is shown as it is. Where BPS left it out, it is computed the way BPS does, from the index of
//! the same base year, and only without an index from the chain of monthly rates. Every figure says which it is.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, Months, NaiveDate};
use kernel::inflasi::{laju_ihk, rantai_bulanan};
use serde::Serialize;

use crate::indikator_makro::{KODE_NASIONAL, KODE_PROVINSI};

/// Regions in the order they are shown, with the name BPS uses.
pub const WILAYAH: [(&str, &str); 7] = [
    (KODE_PROVINSI, "Provinsi Aceh"),
    ("1106", "Kab. Aceh Tengah"),
    ("1107", "Kota Meulaboh"),
    ("1114", "Kab. Aceh Tamiang"),
    ("1171", "Kota Banda Aceh"),
    ("1174", "Kota Lhokseumawe"),
    (KODE_NASIONAL, "Indonesia"),
];

/// Keys of `indikator_makro` read here.
pub const KUNCI: [&str; 7] = [
    "inflasi_mtm_kota",
    "inflasi_tahunan_kota",
    "inflasi_mtm",
    "inflasi_yoy",
    "inflasi_ytd",
    "ihk",
    "ihk_150",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Metode {
    /// Published by BPS.
    Resmi,
    /// Ratio of two published index values, the method of BPS.
    RasioIhk,
    /// Product of published monthly rates; may differ by up to 0.03 points.
    RantaiBulanan,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Angka {
    pub nilai: f64,
    pub metode: Metode,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Titik {
    pub periode: NaiveDate,
    pub mtm: f64,
    pub ihk: Option<f64>,
    pub ytd: Option<Angka>,
    pub yoy: Option<Angka>,
}

/// Inflation of a whole calendar year, or of the year so far (`selesai` false).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tahun {
    pub tahun: i32,
    pub nilai: f64,
    pub metode: Metode,
    pub selesai: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeriInflasi {
    pub kode: &'static str,
    pub nama: &'static str,
    pub bulanan: Vec<Titik>,
    pub tahunan: Vec<Tahun>,
}

/// `(key, region, first day of the period, value)`.
pub type Observasi = (String, String, NaiveDate, f64);

/// Series per region, months ascending; regions without a monthly rate are left out.
pub fn susun(observasi: &[Observasi]) -> Vec<SeriInflasi> {
    let mut peta: BTreeMap<(&str, &str, NaiveDate), f64> = BTreeMap::new();
    for (kunci, wilayah, periode, nilai) in observasi.iter().filter(|o| o.3.is_finite()) {
        peta.insert((kunci, wilayah, *periode), *nilai);
    }
    WILAYAH
        .iter()
        .filter_map(|(kode, nama)| {
            let ambil = |kunci: &str, p: NaiveDate| peta.get(&(kunci, *kode, p)).copied();
            let mtm = |p: NaiveDate| ambil("inflasi_mtm_kota", p).or_else(|| ambil("inflasi_mtm", p));
            let bulan: BTreeSet<NaiveDate> = peta
                .keys()
                .filter(|(k, w, _)| w == kode && matches!(*k, "inflasi_mtm_kota" | "inflasi_mtm"))
                .map(|(.., p)| *p)
                .collect();
            // Both index tables are on 2022=100, but one rate never mixes them.
            let rasio = |p: NaiveDate, dasar: NaiveDate| {
                ["ihk", "ihk_150"]
                    .iter()
                    .find_map(|k| laju_ihk(ambil(k, p)?, ambil(k, dasar)?))
            };
            let hitung = |resmi: Option<f64>, p: NaiveDate, dasar: Option<NaiveDate>| -> Option<Angka> {
                if let Some(nilai) = resmi {
                    return Some(Angka {
                        nilai,
                        metode: Metode::Resmi,
                    });
                }
                let dasar = dasar?;
                if let Some(nilai) = rasio(p, dasar) {
                    return Some(Angka {
                        nilai,
                        metode: Metode::RasioIhk,
                    });
                }
                let n = (p.year() - dasar.year()) * 12 + p.month0() as i32 - dasar.month0() as i32;
                rantai_bulanan((1..=n).map(|i| dasar.checked_add_months(Months::new(i as u32)).and_then(mtm)))
                    .map(|nilai| Angka {
                        nilai,
                        metode: Metode::RantaiBulanan,
                    })
            };
            let bulanan: Vec<Titik> = bulan
                .iter()
                .filter_map(|&p| {
                    Some(Titik {
                        periode: p,
                        mtm: mtm(p)?,
                        ihk: ambil("ihk", p).or_else(|| ambil("ihk_150", p)),
                        ytd: hitung(
                            ambil("inflasi_ytd", p),
                            p,
                            NaiveDate::from_ymd_opt(p.year() - 1, 12, 1),
                        ),
                        yoy: hitung(ambil("inflasi_yoy", p), p, p.checked_sub_months(Months::new(12))),
                    })
                })
                .collect();
            // The year is its last month against December before: the calendar-year rate of that month.
            let mut akhir: BTreeMap<i32, &Titik> = BTreeMap::new();
            for t in &bulanan {
                akhir.insert(t.periode.year(), t);
            }
            let tahunan = akhir
                .into_iter()
                .filter_map(|(tahun, t)| {
                    let selesai = t.periode.month() == 12;
                    let resmi = NaiveDate::from_ymd_opt(tahun, 1, 1)
                        .and_then(|p| ambil("inflasi_tahunan_kota", p))
                        .filter(|_| selesai)
                        .map(|nilai| Angka {
                            nilai,
                            metode: Metode::Resmi,
                        });
                    let a = resmi.or(t.ytd)?;
                    Some(Tahun {
                        tahun,
                        nilai: a.nilai,
                        metode: a.metode,
                        selesai,
                    })
                })
                .collect();
            (!bulanan.is_empty()).then_some(SeriInflasi {
                kode,
                nama,
                bulanan,
                tahunan,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(kunci: &str, wilayah: &str, y: i32, m: u32, nilai: f64) -> Observasi {
        (
            kunci.into(),
            wilayah.into(),
            NaiveDate::from_ymd_opt(y, m, 1).unwrap(),
            nilai,
        )
    }

    #[test]
    fn published_rate_then_index_then_chain() {
        let mut data = vec![o("inflasi_tahunan_kota", "1171", 2023, 1, 1.53)];
        let mtm23 = [
            0.61, 0.57, -0.57, 0.18, 0.13, 0.06, 0.3, -0.27, 0.14, -0.25, 0.38, 0.25,
        ];
        let mtm24 = [
            0.56, 0.55, 0.25, -0.2, 0.44, -0.19, 1.07, 0.04, -0.89, 0.09, 0.18, 0.25,
        ];
        for (i, (a, b)) in mtm23.into_iter().zip(mtm24).enumerate() {
            data.push(o("inflasi_mtm_kota", "1171", 2023, i as u32 + 1, a));
            data.push(o("inflasi_mtm_kota", "1171", 2024, i as u32 + 1, b));
        }
        data.extend([
            o("ihk_150", "1171", 2024, 12, 106.41),
            o("ihk_150", "1171", 2024, 1, 104.74),
            o("inflasi_mtm_kota", "1171", 2025, 1, -0.47),
            o("ihk_150", "1171", 2025, 1, 105.91),
        ]);
        let seri = susun(&data);
        assert_eq!(seri.len(), 1);
        let s = &seri[0];
        assert_eq!((s.nama, s.bulanan.len()), ("Kota Banda Aceh", 25));
        assert_eq!(s.bulanan[0].yoy, None, "2022 is not there to compare with");
        assert_eq!(s.bulanan[12].yoy.map(|a| a.metode), Some(Metode::RantaiBulanan));
        let jan25 = &s.bulanan[24];
        assert_eq!(
            jan25.yoy,
            Some(Angka {
                nilai: 1.12,
                metode: Metode::RasioIhk
            })
        );
        assert_eq!(
            jan25.ytd,
            Some(Angka {
                nilai: -0.47,
                metode: Metode::RasioIhk
            })
        );
        assert_eq!(
            s.tahunan[0],
            Tahun {
                tahun: 2023,
                nilai: 1.53,
                metode: Metode::Resmi,
                selesai: true
            }
        );
        assert_eq!(
            (s.tahunan[1].metode, s.tahunan[1].selesai),
            (Metode::RantaiBulanan, true)
        );
        assert!((s.tahunan[1].nilai - 2.16).abs() < 0.04, "{}", s.tahunan[1].nilai);
        assert_eq!((s.tahunan[2].tahun, s.tahunan[2].selesai), (2025, false));

        data.push(o("inflasi_yoy", "1171", 2025, 1, 1.13));
        assert_eq!(
            susun(&data)[0].bulanan[24].yoy,
            Some(Angka {
                nilai: 1.13,
                metode: Metode::Resmi
            })
        );
    }

    #[test]
    fn a_missing_month_breaks_the_chain_instead_of_counting_as_zero() {
        let mut data: Vec<Observasi> = (1..=12)
            .map(|m| o("inflasi_mtm_kota", "1107", 2019, m, 0.1))
            .collect();
        data.remove(5);
        let s = &susun(&data)[0];
        assert_eq!(s.bulanan.last().unwrap().ytd, None);
        assert!(s.tahunan.is_empty());
        assert!(susun(&[o("ihk", "1171", 2026, 1, 111.0)]).is_empty());
    }
}
