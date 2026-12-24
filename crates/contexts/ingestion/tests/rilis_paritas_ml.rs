//! The data schedule (`jadwal_rilis`) and the ML macro features (`ml_domain::indicators`) must agree on when a BPS
//! value is public: the schedule tells users when to pull again, ML refuses to read a value before that day.

use chrono::NaiveDate;
use ingestion::jadwal_rilis::{Frekuensi, tanggal_rilis_bps};
use ml_domain::indicators::bps_release_date;

/// Every BPS WebAPI key with a release calendar, with the frequency its crawler spec stores, and the months a
/// period can start in (wages are surveyed in February and August only).
const KUNCI: &[(&str, &str, &[u32])] = &[
    ("inflasi_mtm", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("inflasi_yoy", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("inflasi_ytd", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("ihk", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("ihk_150", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("inflasi_mtm_kota", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("inflasi_tahunan_kota", "TAHUNAN", &[1]),
    ("ntp", "BULANAN", &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
    ("upah_buruh", "BULANAN", &[2, 8]),
    ("produksi_padi", "TAHUNAN", &[1]),
    ("tpt", "TAHUNAN", &[1]),
    ("tpak", "TAHUNAN", &[1]),
    ("pdrb_adhb", "TAHUNAN", &[1]),
    ("pdrb_adhk", "TAHUNAN", &[1]),
    ("pertumbuhan_ekonomi", "TAHUNAN", &[1]),
    ("pengeluaran_per_kapita", "TAHUNAN", &[1]),
    ("produksi_kayu", "TAHUNAN", &[1]),
    ("produksi_perikanan", "TAHUNAN", &[1]),
];

#[test]
fn schedule_and_ml_release_dates_are_equal() {
    let mut dibandingkan = 0;
    for (kunci, frekuensi, bulan) in KUNCI {
        let f = Frekuensi::dari_kode(frekuensi).expect("frekuensi dikenal");
        for tahun in 2023..=2027 {
            for &b in *bulan {
                let periode = NaiveDate::from_ymd_opt(tahun, b, 1).expect("tanggal sah");
                let jadwal = tanggal_rilis_bps(kunci, f, periode);
                assert!(jadwal.is_some(), "{kunci} {periode}: jadwal tanpa tanggal rilis");
                assert_eq!(jadwal, bps_release_date(kunci, frekuensi, periode), "{kunci} {periode}");
                dibandingkan += 1;
            }
        }
    }
    assert_eq!(dibandingkan, 5 * (7 * 12 + 2 + 10));
}

#[test]
fn skipped_key_has_no_schedule_date() {
    let periode = NaiveDate::from_ymd_opt(2025, 1, 1).expect("tanggal sah");
    assert_eq!(tanggal_rilis_bps("pengeluaran_makanan", Frekuensi::Tahunan, periode), None);
}
