//! The four cards of the operational dashboard, from daily facts (numerator and denominator kept apart, so a rate is
//! always `sum / sum` and never an average of percentages).

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

use crate::saringan::Saringan;

/// Validation rate of a day covers this many days up to it.
const HARI_VALIDASI: i64 = 7;
/// Days compared by the change below a card.
const HARI_BANDING: i64 = 7;

/// Facts of one indicator on one day, already summed over the regencies and commodities in scope.
#[derive(Debug, Clone, PartialEq)]
pub struct FaktaKpi {
    pub indikator: String,
    pub tanggal: NaiveDate,
    pub pembilang: f64,
    pub penyebut: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TargetKpi {
    pub indikator: String,
    pub target: f64,
    /// `TURUN`: lower is better.
    pub turun: bool,
}

/// `KpiResponse` of the web.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KartuKpi {
    pub id: &'static str,
    pub label: String,
    pub nilai: f64,
    pub format: &'static str,
    pub delta: f64,
    pub keterangan_delta: &'static str,
    pub tren: Vec<f64>,
    pub tone: &'static str,
    pub href: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
enum Hitung {
    Jumlah,
    RasioSepekan,
    Rasio,
}

struct Definisi {
    id: &'static str,
    label: &'static str,
    href: &'static str,
    keterangan: &'static str,
    hitung: Hitung,
}

const KARTU: [Definisi; 4] = [
    Definisi { id: "entri", label: "Entri harga hari ini", href: "/data/harga", keterangan: "dari 7 hari sebelumnya", hitung: Hitung::Jumlah },
    Definisi { id: "validasi", label: "Tingkat validasi", href: "/data/harga?status=DIAJUKAN", keterangan: "poin dari pekan lalu", hitung: Hitung::RasioSepekan },
    Definisi { id: "waspada", label: "Komoditas di atas ambang", href: "/ews", keterangan: "komoditas sejak kemarin", hitung: Hitung::Jumlah },
    Definisi { id: "cs", label: "Utilisasi cold storage", href: "/cold-storage", keterangan: "poin dari pekan lalu", hitung: Hitung::Rasio },
];

/// First day of facts the cards of this filter need.
pub fn awal_fakta(s: &Saringan) -> NaiveDate {
    awal_hitung(s) - Duration::days(HARI_VALIDASI - 1)
}

/// Two full weeks are needed to compare them, even when the trend shown is shorter.
fn awal_hitung(s: &Saringan) -> NaiveDate {
    s.dari.min(s.sampai - Duration::days(2 * HARI_BANDING - 1))
}

/// Targets apply to the whole province only, so the caller passes none for a filtered view.
pub fn rakit(fakta: &[FaktaKpi], s: &Saringan, hari_ini: NaiveDate, target: &[TargetKpi]) -> Vec<KartuKpi> {
    let per_hari: HashMap<(&str, NaiveDate), (f64, f64)> =
        fakta.iter().map(|f| ((f.indikator.as_str(), f.tanggal), (f.pembilang, f.penyebut))).collect();
    let awal = awal_hitung(s);
    let awal_tren = (s.dari - awal).num_days() as usize;

    KARTU
        .iter()
        .map(|d| {
            let titik = |hari: NaiveDate| per_hari.get(&(d.id, hari)).copied().unwrap_or_default();
            let nilai: Vec<f64> = awal
                .iter_days()
                .take_while(|h| *h <= s.sampai)
                .map(|h| match d.hitung {
                    Hitung::Jumlah => titik(h).0,
                    Hitung::Rasio => persen(titik(h)),
                    Hitung::RasioSepekan => persen(
                        (0..HARI_VALIDASI)
                            .map(|n| titik(h - Duration::days(n)))
                            .fold((0.0, 0.0), |(a, b), (p, q)| (a + p, b + q)),
                    ),
                })
                .collect();
            let terakhir = nilai.last().copied().unwrap_or_default();
            let tone = target.iter().find(|t| t.indikator == d.id).map_or("data", |t| nada(terakhir, t));
            KartuKpi {
                id: d.id,
                label: if d.id == "entri" && s.sampai != hari_ini {
                    format!("Entri harga {}", tanggal_id(s.sampai))
                } else {
                    d.label.into()
                },
                nilai: bulat(terakhir),
                format: if d.hitung == Hitung::Jumlah { "angka" } else { "persen" },
                delta: bulat(delta(d.id, &nilai)),
                keterangan_delta: d.keterangan,
                tren: nilai[awal_tren..].iter().map(|v| bulat(*v)).collect(),
                tone,
                href: d.href,
            }
        })
        .collect()
}

fn persen((pembilang, penyebut): (f64, f64)) -> f64 {
    if penyebut > 0.0 { 100.0 * pembilang / penyebut } else { 0.0 }
}

/// `nilai` always holds at least two weeks.
fn delta(id: &str, nilai: &[f64]) -> f64 {
    let n = nilai.len();
    let pekan = HARI_BANDING as usize;
    match id {
        "entri" => {
            let jumlah = |v: &[f64]| v.iter().sum::<f64>();
            let (kini, lalu) = (jumlah(&nilai[n - pekan..]), jumlah(&nilai[n - 2 * pekan..n - pekan]));
            if lalu == 0.0 { 0.0 } else { (kini - lalu) / lalu * 100.0 }
        }
        "waspada" => nilai[n - 1] - nilai[n - 2],
        _ => nilai[n - 1] - nilai[n - 1 - pekan],
    }
}

fn nada(nilai: f64, t: &TargetKpi) -> &'static str {
    let capaian = match (t.turun, nilai > 0.0) {
        (true, false) => 100.0,
        (true, true) => t.target / nilai * 100.0,
        (false, _) => nilai / t.target * 100.0,
    };
    if capaian >= 100.0 {
        "normal"
    } else if capaian >= 80.0 {
        "waspada"
    } else {
        "defisit"
    }
}

/// One decimal; adding zero turns `-0.0` into `0.0`.
fn bulat(v: f64) -> f64 {
    (v * 10.0).round() / 10.0 + 0.0
}

fn tanggal_id(t: NaiveDate) -> String {
    const BULAN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
    format!("{} {} {}", t.day(), BULAN[t.month0() as usize], t.year())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::saringan::Permintaan;

    fn hari(n: i64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap() - Duration::days(n)
    }

    fn f(indikator: &str, lalu: i64, pembilang: f64, penyebut: f64) -> FaktaKpi {
        FaktaKpi { indikator: indikator.into(), tanggal: hari(lalu), pembilang, penyebut }
    }

    #[test]
    fn a_card_shows_its_own_day_and_not_the_sum_of_all_days() {
        let s = Saringan::baca(&Permintaan::default(), hari(0)).unwrap();
        let mut fakta: Vec<FaktaKpi> = (0..14).map(|n| f("entri", n, if n < 7 { 12.0 } else { 10.0 }, 0.0)).collect();
        // Two days weigh by their entries: 91 of 100, not the average of 10% and 100%.
        fakta.extend([f("validasi", 0, 1.0, 10.0), f("validasi", 1, 90.0, 90.0), f("cs", 0, 60.0, 100.0), f("cs", 7, 50.0, 100.0)]);
        fakta.extend([f("waspada", 0, 5.0, 0.0), f("waspada", 1, 3.0, 0.0)]);
        let target = [
            TargetKpi { indikator: "validasi".into(), target: 90.0, turun: false },
            TargetKpi { indikator: "waspada".into(), target: 4.0, turun: true },
            TargetKpi { indikator: "cs".into(), target: 80.0, turun: false },
        ];
        let k = rakit(&fakta, &s, hari(0), &target);
        let ringkas: Vec<_> = k.iter().map(|k| (k.id, k.nilai, k.delta, k.tone, k.tren.len())).collect();
        assert_eq!(
            ringkas,
            [("entri", 12.0, 20.0, "data", 14), ("validasi", 91.0, 91.0, "normal", 14), ("waspada", 5.0, 2.0, "waspada", 14), ("cs", 60.0, 10.0, "defisit", 14)]
        );
        assert_eq!(k[0].label, "Entri harga hari ini");
    }

    #[test]
    fn a_short_past_range_still_compares_two_weeks() {
        let minta = Permintaan { dari: Some("2026-12-14".into()), sampai: Some("2026-12-15".into()), ..Permintaan::default() };
        let s = Saringan::baca(&minta, hari(0)).unwrap();
        assert_eq!(awal_fakta(&s).to_string(), "2026-11-26");
        let k = rakit(&[], &s, hari(0), &[]);
        assert_eq!((k[0].label.as_str(), k[0].tren.as_slice()), ("Entri harga 15 Des 2026", [0.0, 0.0].as_slice()));
        assert!(k.iter().all(|k| k.nilai == 0.0 && k.delta == 0.0 && k.tone == "data"));
    }
}
