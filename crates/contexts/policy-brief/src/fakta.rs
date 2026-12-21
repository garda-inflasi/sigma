//! From the figures of a month to a list of named facts, each with its source.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::label_periode;

/// Commodities, contributions and alerts named one by one.
const MAKS_DISEBUT: usize = 3;
/// Below this a change counts as stable.
const BATAS_STABIL_PCT: f64 = 0.05;
const DEMO: &str = "DEMO";

#[derive(Debug, Clone, PartialEq)]
pub struct Inflasi {
    pub periode: NaiveDate,
    pub mtm: f64,
    pub yoy: f64,
    pub ytd: f64,
    pub sumber: String,
}

/// Target range of the yearly inflation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sasaran {
    pub bawah: f64,
    pub atas: f64,
}

/// Contribution of a commodity to inflation, in percentage points.
#[derive(Debug, Clone, PartialEq)]
pub struct Andil {
    pub komoditas: String,
    pub andil: f64,
    pub sumber: String,
}

/// Average consumer price of this month and the month before, from the same source.
#[derive(Debug, Clone, PartialEq)]
pub struct HargaBulanan {
    pub komoditas: String,
    pub rata_ini: f64,
    pub rata_lalu: f64,
    pub sumber: String,
}

impl HargaBulanan {
    fn perubahan_pct(&self) -> f64 {
        (self.rata_ini - self.rata_lalu) / self.rata_lalu * 100.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JumlahAlert {
    pub kritis: i64,
    pub siaga: i64,
    pub waspada: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub komoditas: Option<String>,
    pub wilayah: String,
    pub tingkat: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Proyeksi {
    pub komoditas: String,
    pub horizon_hari: i32,
    pub perubahan_pct: f64,
    /// Name of the model as registered.
    pub model: String,
    /// `MODEL`, `SIKLUS_ML` or `DEMO`.
    pub sumber: String,
}

/// Everything known about the month; what is missing stays empty.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DataPeriode {
    pub inflasi: Option<Inflasi>,
    pub sasaran: Option<Sasaran>,
    pub andil: Vec<Andil>,
    pub harga: Vec<HargaBulanan>,
    pub jumlah_alert: JumlahAlert,
    /// The most severe alerts, worst first.
    pub alert: Vec<Alert>,
    pub proyeksi: Vec<Proyeksi>,
}

/// One named value. Facts without a source are not cited.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fakta {
    pub id: String,
    pub label: String,
    pub nilai: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sumber: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Konteks {
    pub periode: NaiveDate,
    pub fakta: Vec<Fakta>,
}

impl Konteks {
    pub fn cari(&self, id: &str) -> Option<&Fakta> {
        self.fakta.iter().find(|f| f.id == id)
    }

    pub fn bangun(periode: NaiveDate, d: &DataPeriode) -> Self {
        let mut k = Self { periode, fakta: Vec::new() };
        let mut demo = false;
        k.tambah("PERIODE", "Periode brief", label_periode(periode), "");
        k.tambah("WILAYAH", "Wilayah", "Provinsi Aceh".into(), "");

        if let Some(i) = &d.inflasi {
            let sumber = format!("inflasi_bulanan ({})", i.sumber);
            demo |= i.sumber == DEMO;
            k.tambah("INFLASI_PERIODE", "Bulan data inflasi", label_periode(i.periode), &sumber);
            k.tambah("INFLASI_MTM", "Inflasi bulanan (month-to-month)", persen(i.mtm), &sumber);
            k.tambah("INFLASI_YOY", "Inflasi tahunan (year-on-year)", persen(i.yoy), &sumber);
            k.tambah("INFLASI_YTD", "Inflasi sejak awal tahun (year-to-date)", persen(i.ytd), &sumber);
            if let Some(s) = d.sasaran {
                k.tambah("TARGET_BAWAH", "Batas bawah sasaran inflasi", persen(s.bawah), "target_inflasi");
                k.tambah("TARGET_ATAS", "Batas atas sasaran inflasi", persen(s.atas), "target_inflasi");
                k.tambah("STATUS_SASARAN", "Posisi inflasi tahunan terhadap sasaran", posisi_sasaran(i.yoy, s).into(),
                    "target_inflasi dan inflasi_bulanan");
            }
        }
        for (n, a) in d.andil.iter().take(MAKS_DISEBUT).enumerate() {
            let sumber = format!("andil_inflasi ({})", a.sumber);
            demo |= a.sumber == DEMO;
            k.kelompok("ANDIL", n, "KOMODITAS", "Komoditas penyumbang inflasi", a.komoditas.clone(), &sumber);
            k.kelompok("ANDIL", n, "NILAI", &format!("Andil {} terhadap inflasi", a.komoditas),
                format!("{} poin persen", koma(a.andil, 2)), &sumber);
        }

        let mut harga: Vec<&HargaBulanan> = d.harga.iter().filter(|h| h.rata_lalu > 0.0).collect();
        harga.sort_by(|a, b| b.perubahan_pct().abs().total_cmp(&a.perubahan_pct().abs()));
        for (n, h) in harga.into_iter().take(MAKS_DISEBUT).enumerate() {
            let (nama, pct) = (&h.komoditas, h.perubahan_pct());
            k.kelompok("HARGA", n, "KOMODITAS", "Komoditas dengan perubahan harga terbesar", nama.clone(), &h.sumber);
            k.kelompok("HARGA", n, "RATA", &format!("Harga rata-rata {nama} bulan ini"), rupiah(h.rata_ini), &h.sumber);
            k.kelompok("HARGA", n, "PERUBAHAN", &format!("Perubahan harga {nama} dibanding bulan sebelumnya"),
                persen_bertanda(pct), &h.sumber);
            k.kelompok("HARGA", n, "ARAH", &format!("Arah harga {nama}"), arah(pct).into(), &h.sumber);
        }

        let j = d.jumlah_alert;
        let total = j.kritis + j.siaga + j.waspada;
        if total > 0 {
            for (id, label, n) in [
                ("EWS_TOTAL", "Jumlah peringatan dini pada periode", total),
                ("EWS_KRITIS", "Peringatan tingkat kritis", j.kritis),
                ("EWS_SIAGA", "Peringatan tingkat siaga", j.siaga),
                ("EWS_WASPADA", "Peringatan tingkat waspada", j.waspada),
            ] {
                k.tambah(id, label, n.to_string(), "ews_alert");
            }
            for (n, a) in d.alert.iter().take(MAKS_DISEBUT).enumerate() {
                let komoditas = a.komoditas.clone().unwrap_or_else(|| "komoditas umum".into());
                k.kelompok("EWS", n, "KOMODITAS", "Komoditas pada peringatan terparah", komoditas, "ews_alert");
                k.kelompok("EWS", n, "WILAYAH", "Wilayah peringatan terparah", a.wilayah.clone(), "ews_alert");
                k.kelompok("EWS", n, "LEVEL", "Tingkat peringatan terparah", a.tingkat.to_lowercase(), "ews_alert");
            }
        }

        // The naive baseline keeps the last price: it foresees no change and says nothing about the coming weeks.
        let mut proyeksi: Vec<&Proyeksi> = d.proyeksi.iter().filter(|p| p.perubahan_pct.abs() >= BATAS_STABIL_PCT).collect();
        proyeksi.sort_by(|a, b| {
            b.perubahan_pct.abs().total_cmp(&a.perubahan_pct.abs()).then_with(|| a.komoditas.cmp(&b.komoditas))
        });
        proyeksi.truncate(MAKS_DISEBUT);
        demo |= proyeksi.iter().any(|p| p.sumber == DEMO);
        for (n, p) in proyeksi.into_iter().enumerate() {
            let sumber = format!("prediksi harga ({})", p.sumber);
            if n == 0 {
                k.tambah("PROYEKSI_HORIZON", "Horizon proyeksi", format!("{} hari", p.horizon_hari), &sumber);
            }
            let (nama, pct) = (&p.komoditas, p.perubahan_pct);
            let model = if p.sumber == DEMO { "data demo, bukan keluaran model".into() } else { format!("model {}", p.model) };
            k.kelompok("PROYEKSI", n, "MODEL", &format!("Asal proyeksi {nama}"), model, &sumber);
            k.kelompok("PROYEKSI", n, "KOMODITAS", "Komoditas dengan proyeksi perubahan terbesar", nama.clone(), &sumber);
            k.kelompok("PROYEKSI", n, "PERUBAHAN", &format!("Proyeksi perubahan harga {nama}"), persen_bertanda(pct), &sumber);
            k.kelompok("PROYEKSI", n, "ARAH", &format!("Arah proyeksi harga {nama}"), arah(pct).into(), &sumber);
        }
        if demo {
            k.tambah("CATATAN_DATA", "Catatan keandalan data",
                "sebagian angka berasal dari data demo dan bukan data resmi".into(), "sistem");
        }
        k
    }

    fn tambah(&mut self, id: &str, label: &str, nilai: String, sumber: &str) {
        self.fakta.push(Fakta { id: id.into(), label: label.into(), nilai, sumber: sumber.into() });
    }

    /// Fact about the n-th item of a group, such as `HARGA_1_RATA`.
    fn kelompok(&mut self, kelompok: &str, n: usize, atribut: &str, label: &str, nilai: String, sumber: &str) {
        self.tambah(&format!("{kelompok}_{}_{atribut}", n + 1), label, nilai, sumber);
    }
}

fn posisi_sasaran(yoy: f64, s: Sasaran) -> &'static str {
    if yoy > s.atas {
        "berada di atas batas atas sasaran inflasi"
    } else if yoy < s.bawah {
        "berada di bawah batas bawah sasaran inflasi"
    } else {
        "berada dalam koridor sasaran inflasi"
    }
}

fn arah(pct: f64) -> &'static str {
    if pct.abs() < BATAS_STABIL_PCT {
        "stabil"
    } else if pct > 0.0 {
        "naik"
    } else {
        "turun"
    }
}

/// Rounded, with a comma and without trailing zeros.
fn koma(v: f64, desimal: i32) -> String {
    let skala = 10f64.powi(desimal);
    let v = (v * skala).round() / skala;
    (if v == 0.0 { 0.0 } else { v }).to_string().replace('.', ",")
}

fn persen(v: f64) -> String {
    format!("{}%", koma(v, 2))
}

fn persen_bertanda(v: f64) -> String {
    let teks = koma(v, 1);
    if v > 0.0 && teks != "0" { format!("+{teks}%") } else { format!("{teks}%") }
}

fn rupiah(v: f64) -> String {
    let digit = format!("{v:.0}");
    let mut out = String::from("Rp");
    for (i, c) in digit.chars().enumerate() {
        if i > 0 && (digit.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_written_the_indonesian_way() {
        assert_eq!((persen(2.84), persen(0.0), koma(-0.001, 2)), ("2,84%".into(), "0%".into(), "0".into()));
        assert_eq!((persen_bertanda(9.46), persen_bertanda(-7.8)), ("+9,5%".into(), "-7,8%".into()));
        assert_eq!((rupiah(57_442.0), rupiah(900.0), rupiah(1_234_567.4)), ("Rp57.442".into(), "Rp900".into(), "Rp1.234.567".into()));
    }

    #[test]
    fn only_data_that_exists_becomes_a_fact() {
        let periode = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let kosong = Konteks::bangun(periode, &DataPeriode::default());
        assert_eq!(kosong.fakta.len(), 2, "{:?}", kosong.fakta);

        let h = |nama: &str, ini, lalu| HargaBulanan { komoditas: nama.into(), rata_ini: ini, rata_lalu: lalu, sumber: "harga_eksternal".into() };
        let k = Konteks::bangun(periode, &DataPeriode {
            harga: vec![h("Beras", 14_100.0, 14_000.0), h("Cabai", 40_000.0, 50_000.0)],
            ..DataPeriode::default()
        });
        assert_eq!(k.cari("HARGA_1_KOMODITAS").unwrap().nilai, "Cabai", "largest change first");
        assert_eq!(k.cari("HARGA_1_PERUBAHAN").unwrap().nilai, "-20%");
        assert!(k.cari("INFLASI_MTM").is_none() && k.cari("EWS_TOTAL").is_none());
        let p = |nama: &str, pct| Proyeksi { komoditas: nama.into(), horizon_hari: 14, perubahan_pct: pct, model: "M".into(), sumber: "SIKLUS_ML".into() };
        let k = Konteks::bangun(periode, &DataPeriode { proyeksi: vec![p("Tetap", 0.0), p("Berubah", -1.0)], ..DataPeriode::default() });
        assert_eq!((k.cari("PROYEKSI_1_KOMODITAS").unwrap().nilai.as_str(), k.cari("PROYEKSI_2_KOMODITAS")), ("Berubah", None));
    }
}
