//! Copying a year: fixed Gregorian dates repeat, Hijri dates are computed, everything decided per year is not copied.

use chrono::{Datelike, NaiveDate, TimeDelta};

use crate::hijriah::dalam_tahun;
use crate::isian::Isian;

/// Hijri month and day an event starts on, days from there to its first day, and how it ends.
struct Pola {
    seri: &'static str,
    bulan: u32,
    hari: u32,
    geser: i64,
    akhir: Akhir,
}

enum Akhir {
    /// As long as the copied event.
    SamaPanjang,
    /// The day before this Hijri month and day of the same Hijri year.
    Sebelum(u32, u32),
}

const POLA: &[Pola] = &[
    Pola {
        seri: "RAMADAN",
        bulan: 9,
        hari: 1,
        geser: 0,
        akhir: Akhir::Sebelum(10, 1),
    },
    Pola {
        seri: "NUZULUL_QURAN",
        bulan: 9,
        hari: 17,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "IDULFITRI",
        bulan: 10,
        hari: 1,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "IDULADHA",
        bulan: 12,
        hari: 10,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "MEUGANG_RAMADAN",
        bulan: 9,
        hari: 1,
        geser: -2,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "MEUGANG_IDULFITRI",
        bulan: 10,
        hari: 1,
        geser: -2,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "MEUGANG_IDULADHA",
        bulan: 12,
        hari: 10,
        geser: -2,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "MUHARAM",
        bulan: 1,
        hari: 1,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "MAULID",
        bulan: 3,
        hari: 12,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
    Pola {
        seri: "KENDURI_MAULID",
        bulan: 3,
        hari: 12,
        geser: 0,
        akhir: Akhir::Sebelum(6, 1),
    },
    Pola {
        seri: "ISRA_MIKRAJ",
        bulan: 7,
        hari: 27,
        geser: 0,
        akhir: Akhir::SamaPanjang,
    },
];

/// Public holidays whose date moves and is only known from the yearly decree.
const BERGESER: &[&str] = &[
    "IMLEK",
    "NYEPI",
    "WAFAT_YESUS",
    "PASKAH",
    "KENAIKAN_YESUS",
    "WAISAK",
];

/// What becomes of one event in the new year.
#[derive(Debug, Clone, PartialEq)]
pub enum HasilSalin {
    Buat(Vec<Isian>),
    Lewati(&'static str),
}

fn ganti_tahun(d: NaiveDate, ke: i32) -> Option<NaiveDate> {
    // 29 February falls back to the 28th.
    d.with_year(ke).or_else(|| NaiveDate::from_ymd_opt(ke, 2, 28))
}

/// Drafts of `isi` for the Gregorian year `ke`. `hari_ini` becomes the day the estimate is known.
pub fn salin(isi: &Isian, ke: i32, hari_ini: NaiveDate) -> HasilSalin {
    match isi.kategori.as_str() {
        "BENCANA" => return HasilSalin::Lewati("bencana tidak berulang"),
        "CUTI_BERSAMA" => return HasilSalin::Lewati("cuti bersama ditetapkan SKB setiap tahun"),
        "LIBUR_DAERAH" => return HasilSalin::Lewati("libur daerah ditetapkan setiap tahun"),
        _ => {}
    }
    if BERGESER.contains(&isi.seri_kode.as_str()) {
        return HasilSalin::Lewati("tanggalnya bergeser; tunggu SKB tahun itu");
    }
    let lama = isi
        .tanggal_selesai
        .map_or(0, |s| (s - isi.tanggal_mulai).num_days());
    let dasar = Isian {
        regulasi_id: None,
        url_sumber: None,
        diketahui_pada: hari_ini,
        catatan: format!("Disalin dari tahun {}.", isi.tanggal_mulai.year()),
        ..isi.clone()
    };
    let Some(p) = POLA.iter().find(|p| p.seri == isi.seri_kode) else {
        let Some(mulai) = ganti_tahun(isi.tanggal_mulai, ke) else {
            return HasilSalin::Lewati("tanggal tidak ada di tahun tujuan");
        };
        let tetap = matches!(
            isi.kategori.as_str(),
            "PERINGATAN" | "LIBUR_NASIONAL" | "KEAGAMAAN"
        );
        let tahun_lama = isi.tanggal_mulai.year().to_string();
        return HasilSalin::Buat(vec![Isian {
            nama: isi.nama.replace(&tahun_lama, &ke.to_string()),
            tanggal_mulai: mulai,
            tanggal_selesai: Some(mulai + TimeDelta::days(lama)),
            tanggal_hijriah: None,
            kepastian: if tetap { "DITETAPKAN" } else { "PERKIRAAN" }.into(),
            ..dasar
        }]);
    };
    let hasil: Vec<Isian> = dalam_tahun(ke, p.bulan, p.hari)
        .into_iter()
        .filter_map(|(h, awal)| {
            let mulai = awal + TimeDelta::days(p.geser);
            let selesai = match p.akhir {
                Akhir::SamaPanjang => mulai + TimeDelta::days(lama),
                Akhir::Sebelum(b, t) => crate::hijriah::ke_masehi(h, b, t)? - TimeDelta::days(1),
            };
            Some(Isian {
                nama: nama_hijriah(&isi.nama, h, isi.tanggal_mulai.year(), ke),
                tanggal_mulai: mulai,
                tanggal_selesai: Some(selesai),
                tanggal_hijriah: Some(format!("{} {} {h}", p.hari, BULAN[p.bulan as usize - 1])),
                kepastian: "PERKIRAAN".into(),
                catatan: format!(
                    "{} Tanggal dari hisab tabular; bisa bergeser 1-2 hari.",
                    dasar.catatan
                ),
                ..dasar.clone()
            })
        })
        .collect();
    if hasil.is_empty() {
        HasilSalin::Lewati("tidak jatuh pada tahun tujuan")
    } else {
        HasilSalin::Buat(hasil)
    }
}

const BULAN: [&str; 12] = [
    "Muharam",
    "Safar",
    "Rabiulawal",
    "Rabiulakhir",
    "Jumadilawal",
    "Jumadilakhir",
    "Rajab",
    "Syakban",
    "Ramadan",
    "Syawal",
    "Zulkaidah",
    "Zulhijah",
];

/// Replace the Hijri (14xx) and Gregorian year in a name.
fn nama_hijriah(nama: &str, hijri: i32, dari: i32, ke: i32) -> String {
    nama.split(' ')
        .map(|kata| match kata.parse::<i32>() {
            Ok(y) if (1400..1600).contains(&y) => hijri.to_string(),
            Ok(y) if y == dari => ke.to_string(),
            _ => kata.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isian::tests::{d, meugang};

    fn satu(h: HasilSalin) -> Isian {
        match h {
            HasilSalin::Buat(v) if v.len() == 1 => v[0].clone(),
            lain => panic!("{lain:?}"),
        }
    }

    #[test]
    fn hijri_events_move_and_stay_an_estimate() {
        let b = satu(salin(&meugang(), 2028, d("2026-12-23")));
        // Official table: 1 Ramadan 1449 = 28 January 2028, so meugang is 26-27 January.
        assert!((b.tanggal_mulai - d("2028-01-26")).num_days().abs() <= 2);
        assert_eq!((b.tanggal_selesai.unwrap() - b.tanggal_mulai).num_days(), 1);
        assert_eq!(
            (b.nama.as_str(), b.kepastian.as_str()),
            ("Meugang Ramadan 1449 H", "PERKIRAAN")
        );
        assert_eq!(b.diketahui_pada, d("2026-12-23"));
    }

    #[test]
    fn two_ramadans_in_one_year_give_two_drafts() {
        let r = Isian {
            seri_kode: "RAMADAN".into(),
            ..meugang()
        };
        match salin(&r, 2030, d("2026-12-23")) {
            HasilSalin::Buat(v) => {
                assert_eq!(v.len(), 2);
                assert!(
                    v.iter()
                        .all(|x| (28..=30)
                            .contains(&(x.tanggal_selesai.unwrap() - x.tanggal_mulai).num_days()))
                );
            }
            lain => panic!("{lain:?}"),
        }
    }

    #[test]
    fn fixed_dates_repeat_and_yearly_decisions_do_not() {
        let tetap = Isian {
            seri_kode: "KEMERDEKAAN".into(),
            nama: "Proklamasi 2027".into(),
            kategori: "LIBUR_NASIONAL".into(),
            hari_libur: true,
            tanggal_mulai: d("2027-08-17"),
            tanggal_selesai: Some(d("2027-08-17")),
            regulasi_id: Some(uuid::Uuid::from_u128(1)),
            ..meugang()
        };
        let b = satu(salin(&tetap, 2028, d("2026-12-23")));
        assert_eq!(
            (b.tanggal_mulai, b.nama.as_str()),
            (d("2028-08-17"), "Proklamasi 2028")
        );
        assert_eq!(b.regulasi_id, None, "dasar hukum tahun lama tidak ikut");
        for k in ["CUTI_BERSAMA", "LIBUR_DAERAH", "BENCANA"] {
            let isi = Isian {
                kategori: k.into(),
                ..tetap.clone()
            };
            assert!(
                matches!(salin(&isi, 2028, d("2026-12-23")), HasilSalin::Lewati(_)),
                "{k}"
            );
        }
        let imlek = Isian {
            seri_kode: "IMLEK".into(),
            ..tetap
        };
        assert!(matches!(
            salin(&imlek, 2028, d("2026-12-23")),
            HasilSalin::Lewati(_)
        ));
    }
}
