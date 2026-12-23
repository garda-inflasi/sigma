//! Rows of a CSV/XLSX calendar file. Every cell is text or a number; each refused cell is reported with its file row.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::isian::{GalatIsian, Isian};

pub const MAKS_BARIS: usize = 1000;
pub const MAKS_GALAT: usize = 200;
/// Row 1 is the header.
const BARIS_PERTAMA: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GalatBaris {
    pub baris: usize,
    pub kolom: String,
    pub pesan: String,
}

/// What the database knows and the rows refer to.
#[derive(Debug, Clone, Default)]
pub struct Rujukan {
    /// (kind, number, year) → id.
    pub regulasi: BTreeMap<(String, String, i64), Uuid>,
    pub kabupaten: BTreeSet<String>,
    pub komoditas: BTreeSet<String>,
}

fn teks(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

/// One file row as the body a single event would have.
fn badan(baris: &Map<String, Value>, rujukan: &Rujukan) -> Result<Map<String, Value>, GalatIsian> {
    let mut out = Map::new();
    let mut reg: [String; 3] = Default::default();
    for (k, v) in baris {
        let s = teks(v);
        match k.trim() {
            "regulasi_jenis" => reg[0] = s.to_ascii_uppercase(),
            "regulasi_nomor" => reg[1] = s,
            "regulasi_tahun" => reg[2] = s,
            "hari_libur" if s.is_empty() => {}
            "hari_libur" => {
                let b = match s.to_ascii_lowercase().as_str() {
                    "ya" | "true" | "1" => true,
                    "tidak" | "false" | "0" => false,
                    _ => return Err(GalatIsian::baru("hari_libur", "isi ya atau tidak")),
                };
                out.insert("hari_libur".into(), Value::Bool(b));
            }
            kolom @ ("kabupaten" | "komoditas") => {
                let daftar = s
                    .split(';')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(Value::from)
                    .collect();
                out.insert(kolom.into(), Value::Array(daftar));
            }
            "kategori" if s.eq_ignore_ascii_case(crate::BENCANA) => {
                return Err(GalatIsian::baru(
                    "kategori",
                    "bencana ditambah lewat tab Bencana & pemulihan",
                ));
            }
            kolom @ ("kategori" | "kepastian" | "cakupan") => {
                out.insert(kolom.into(), Value::from(s.to_ascii_uppercase()));
            }
            kolom => {
                out.insert(
                    kolom.into(),
                    if s.is_empty() { Value::Null } else { Value::from(s) },
                );
            }
        }
    }
    if reg.iter().any(|s| !s.is_empty()) {
        let [jenis, nomor, tahun] = reg;
        let kunci = (jenis, nomor, tahun.parse().unwrap_or_default());
        let id = rujukan.regulasi.get(&kunci).ok_or_else(|| {
            GalatIsian::baru(
                "regulasi_nomor",
                "regulasi tidak ditemukan; tambahkan dulu di tab Dasar hukum",
            )
        })?;
        out.insert("regulasi_id".into(), Value::from(id.to_string()));
    }
    Ok(out)
}

/// Every valid row and every refused cell (at most [`MAKS_GALAT`]).
pub fn periksa(
    baris: &[Map<String, Value>],
    rujukan: &Rujukan,
    hari_ini: NaiveDate,
) -> (Vec<Isian>, Vec<GalatBaris>) {
    let mut sah = Vec::new();
    let mut galat = Vec::new();
    let mut terlihat = BTreeSet::new();
    for (i, b) in baris.iter().enumerate() {
        let no = i + BARIS_PERTAMA;
        let mut tolak = |g: GalatIsian| {
            if galat.len() < MAKS_GALAT {
                galat.push(GalatBaris {
                    baris: no,
                    kolom: g.kolom.into(),
                    pesan: g.pesan,
                });
            }
        };
        let isi = match badan(b, rujukan).and_then(|m| Isian::baca(&m, None, hari_ini)) {
            Ok(isi) => isi,
            Err(g) => {
                tolak(g);
                continue;
            }
        };
        if let Some(k) = isi.kabupaten.iter().find(|k| !rujukan.kabupaten.contains(*k)) {
            tolak(GalatIsian::baru(
                "kabupaten",
                format!("kabupaten {k} tidak dikenal"),
            ));
            continue;
        }
        if let Some(k) = isi.komoditas.iter().find(|k| !rujukan.komoditas.contains(*k)) {
            tolak(GalatIsian::baru(
                "komoditas",
                format!("komoditas {k} tidak dikenal"),
            ));
            continue;
        }
        if !terlihat.insert((isi.seri_kode.clone(), isi.tanggal_mulai, isi.kabupaten.clone())) {
            tolak(GalatIsian::baru(
                "seri_kode",
                "seri, tanggal mulai, dan cakupan sama dengan baris lain di berkas",
            ));
            continue;
        }
        sah.push(isi);
    }
    (sah, galat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isian::tests::{badan as peta, d};
    use serde_json::json;

    #[test]
    fn rows_are_checked_one_by_one_with_their_file_row() {
        let sah = json!({
            "seri_kode": "FESTIVAL_KOPI", "nama": "Festival Kopi Gayo", "kategori": "event", "hari_libur": "tidak",
            "tanggal_mulai": "2027-07-01", "tanggal_selesai": "2027-07-03", "kepastian": "perkiraan",
            "diketahui_pada": "2026-12-01", "cakupan": "kabupaten", "kabupaten": "1106; 1117", "komoditas": "",
        });
        let ganti = |k: &str, v: Value| {
            let mut m = peta(sah.clone());
            m.insert(k.into(), v);
            m
        };
        let rujukan = Rujukan {
            kabupaten: ["1106", "1117"].map(String::from).into(),
            ..Rujukan::default()
        };
        let baris = [
            peta(sah.clone()),
            peta(sah.clone()),
            ganti("tanggal_selesai", json!("2027-06-01")),
            ganti("kabupaten", json!("1101")),
            ganti("regulasi_nomor", json!("1/2027")),
            ganti("hari_libur", json!("mungkin")),
            ganti("kategori", json!("BENCANA")),
        ];
        let (ok, galat) = periksa(&baris, &rujukan, d("2026-12-23"));
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].kabupaten, ["1106", "1117"]);
        let kolom: Vec<(usize, &str)> = galat.iter().map(|g| (g.baris, g.kolom.as_str())).collect();
        assert_eq!(
            kolom,
            [
                (3, "seri_kode"),
                (4, "tanggal_selesai"),
                (5, "kabupaten"),
                (6, "regulasi_nomor"),
                (7, "hari_libur"),
                (8, "kategori")
            ]
        );
    }
}
