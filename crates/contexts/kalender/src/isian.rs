//! Content of an event as the caller sends it, merged over the stored one for a partial change, and its rules.

use chrono::{Datelike, NaiveDate};
use kernel::{
    KernelError, normalize_multiline, normalize_single_line, validate_code, validate_enum, validate_iso_date,
    validate_komoditas_kode, validate_safe_url, validate_wilayah_kode,
};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{BENCANA, KATEGORI, WAJIB_REGULASI};

pub const KEPASTIAN: &[&str] = &["PERKIRAAN", "DITETAPKAN"];
pub const CAKUPAN: &[&str] = &["PROVINSI", "KABUPATEN"];
pub const JENIS_BENCANA: &[&str] = &[
    "BANJIR",
    "BANJIR_BANDANG",
    "LONGSOR",
    "GEMPA",
    "TSUNAMI",
    "KEKERINGAN",
    "KARHUTLA",
    "ERUPSI",
    "LAINNYA",
];
pub const KEPARAHAN: &[&str] = &["RINGAN", "SEDANG", "BERAT", "SANGAT_BERAT"];
/// Longest event that is not a disaster, in days.
const MAKS_LAMA_HARI: i64 = 366;
const TAHUN_AWAL: i32 = 2000;
const TAHUN_AKHIR: i32 = 2100;

/// A refused field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GalatIsian {
    pub kolom: &'static str,
    pub pesan: String,
}

impl GalatIsian {
    pub fn baru(kolom: &'static str, pesan: impl Into<String>) -> Self {
        Self {
            kolom,
            pesan: pesan.into(),
        }
    }

    fn dari(kolom: &'static str, e: KernelError) -> Self {
        let pesan = match e {
            KernelError::Validation(m) => m,
            lain => lain.to_string(),
        };
        Self::baru(kolom, pesan)
    }
}

impl From<GalatIsian> for KernelError {
    fn from(g: GalatIsian) -> Self {
        Self::Validation(g.pesan)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RincianBencana {
    pub jenis: String,
    pub keparahan: String,
    pub dampak_pasokan: String,
    pub sumber_data: String,
}

/// Checked content of one event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Isian {
    pub seri_kode: String,
    pub nama: String,
    pub deskripsi: String,
    pub kategori: String,
    pub hari_libur: bool,
    pub tanggal_mulai: NaiveDate,
    pub tanggal_selesai: Option<NaiveDate>,
    pub tanggal_hijriah: Option<String>,
    pub kepastian: String,
    pub diketahui_pada: NaiveDate,
    pub cakupan: String,
    /// Sorted, without duplicates; empty for the whole province.
    pub kabupaten: Vec<String>,
    pub komoditas: Vec<String>,
    pub regulasi_id: Option<Uuid>,
    pub url_sumber: Option<String>,
    pub catatan: String,
    pub bencana: Option<RincianBencana>,
}

const KOLOM: &[&str] = &[
    "seri_kode",
    "nama",
    "deskripsi",
    "kategori",
    "hari_libur",
    "tanggal_mulai",
    "tanggal_selesai",
    "tanggal_hijriah",
    "kepastian",
    "diketahui_pada",
    "cakupan",
    "kabupaten",
    "komoditas",
    "regulasi_id",
    "url_sumber",
    "catatan",
    "bencana",
];

/// Reads one body: a field that is absent keeps the stored value, `null` clears it.
struct Pembaca<'a> {
    badan: &'a Map<String, Value>,
}

impl<'a> Pembaca<'a> {
    fn ada(&self, kolom: &str) -> bool {
        self.badan.contains_key(kolom)
    }

    /// `None` = not sent; `Some(None)` = cleared.
    fn teks(&self, kolom: &'static str) -> Result<Option<Option<&'a str>>, GalatIsian> {
        match self.badan.get(kolom) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(None)),
            Some(Value::String(s)) => Ok(Some(Some(s.trim()))),
            Some(_) => Err(GalatIsian::baru(kolom, format!("{kolom} harus berupa teks"))),
        }
    }

    fn wajib<T: Clone>(
        &self,
        kolom: &'static str,
        lama: Option<&T>,
        baca: impl Fn(&str) -> Result<T, KernelError>,
    ) -> Result<T, GalatIsian> {
        match (self.teks(kolom)?, lama) {
            (Some(Some(s)), _) => baca(s).map_err(|e| GalatIsian::dari(kolom, e)),
            (None, Some(l)) => Ok(l.clone()),
            _ => Err(GalatIsian::baru(kolom, format!("{kolom} wajib diisi"))),
        }
    }

    fn opsional<T: Clone>(
        &self,
        kolom: &'static str,
        lama: Option<&T>,
        baca: impl Fn(&str) -> Result<T, KernelError>,
    ) -> Result<Option<T>, GalatIsian> {
        match self.teks(kolom)? {
            None => Ok(lama.cloned()),
            Some(None) => Ok(None),
            Some(Some(s)) => baca(s).map(Some).map_err(|e| GalatIsian::dari(kolom, e)),
        }
    }

    fn panjang(&self, kolom: &'static str, lama: Option<&String>, maks: usize) -> Result<String, GalatIsian> {
        self.opsional(kolom, lama, |s| normalize_multiline(kolom, s, 0, maks, false))
            .map(Option::unwrap_or_default)
    }

    fn daftar(
        &self,
        kolom: &'static str,
        lama: Option<&Vec<String>>,
        baca: impl Fn(&str) -> Result<String, KernelError>,
    ) -> Result<Vec<String>, GalatIsian> {
        let mut out = match self.badan.get(kolom) {
            None => return Ok(lama.cloned().unwrap_or_default()),
            Some(Value::Null) => Vec::new(),
            Some(Value::Array(a)) if a.len() <= 100 => a
                .iter()
                .map(|v| {
                    let s = v
                        .as_str()
                        .ok_or_else(|| GalatIsian::baru(kolom, format!("{kolom} harus daftar kode")))?;
                    baca(s).map_err(|e| GalatIsian::dari(kolom, e))
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(GalatIsian::baru(kolom, format!("{kolom} harus daftar kode"))),
        };
        out.sort();
        out.dedup();
        Ok(out)
    }
}

fn pilihan(
    kolom: &'static str,
    boleh: &'static [&'static str],
) -> impl Fn(&str) -> Result<String, KernelError> {
    move |s| validate_enum(kolom, s, boleh).map(str::to_string)
}

/// `MEUGANG_RAMADAN`-style code that links the same event across years.
pub fn seri_kode(raw: &str) -> Result<String, KernelError> {
    let s = validate_code("seri_kode", &raw.trim().to_ascii_uppercase(), 3, 48)?;
    if s.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        Ok(s)
    } else {
        Err(KernelError::Validation(
            "seri_kode hanya boleh huruf besar, angka, dan garis bawah".into(),
        ))
    }
}

pub fn kabupaten(raw: &str) -> Result<String, KernelError> {
    let k = validate_wilayah_kode(raw)?;
    if k.len() == 4 && k.starts_with("11") {
        Ok(k)
    } else {
        Err(KernelError::Validation(format!(
            "{k} bukan kode kabupaten/kota di Aceh"
        )))
    }
}

pub fn tanggal(kolom: &'static str) -> impl Fn(&str) -> Result<NaiveDate, KernelError> {
    move |s| {
        let d = validate_iso_date(kolom, s)?;
        if (TAHUN_AWAL..=TAHUN_AKHIR).contains(&d.year()) {
            Ok(d)
        } else {
            Err(KernelError::Validation(format!(
                "{kolom} harus antara tahun {TAHUN_AWAL} dan {TAHUN_AKHIR}"
            )))
        }
    }
}

pub fn uuid(kolom: &'static str) -> impl Fn(&str) -> Result<Uuid, KernelError> {
    move |s| Uuid::parse_str(s).map_err(|_| KernelError::Validation(format!("{kolom} tidak valid")))
}

fn baca_bencana(v: &Value, lama: Option<&RincianBencana>) -> Result<RincianBencana, GalatIsian> {
    let Value::Object(m) = v else {
        return Err(GalatIsian::baru("bencana", "bencana harus berupa objek"));
    };
    let p = Pembaca { badan: m };
    Ok(RincianBencana {
        jenis: p.wajib(
            "jenis",
            lama.map(|l| &l.jenis),
            pilihan("jenis bencana", JENIS_BENCANA),
        )?,
        keparahan: p.wajib(
            "keparahan",
            lama.map(|l| &l.keparahan),
            pilihan("keparahan", KEPARAHAN),
        )?,
        dampak_pasokan: p.panjang("dampak_pasokan", lama.map(|l| &l.dampak_pasokan), 2000)?,
        sumber_data: p.panjang("sumber_data", lama.map(|l| &l.sumber_data), 500)?,
    })
}

impl Isian {
    /// The content of `badan` over `lama`, checked. Dates are judged against `hari_ini` (WIB).
    pub fn baca(
        badan: &Map<String, Value>,
        lama: Option<&Self>,
        hari_ini: NaiveDate,
    ) -> Result<Self, GalatIsian> {
        if let Some(k) = badan
            .keys()
            .find(|k| !KOLOM.contains(&k.as_str()) && k.as_str() != "versi")
        {
            return Err(GalatIsian::baru("badan", format!("kolom '{k}' tidak dikenal")));
        }
        let p = Pembaca { badan };
        let kategori = p.wajib(
            "kategori",
            lama.map(|l| &l.kategori),
            pilihan("kategori", KATEGORI),
        )?;
        let resmi = WAJIB_REGULASI.contains(&kategori.as_str());
        let hari_libur = match (badan.get("hari_libur"), lama) {
            (Some(Value::Bool(b)), _) => *b,
            (None, Some(l)) if !p.ada("kategori") => l.hari_libur,
            (None, _) => resmi,
            _ => return Err(GalatIsian::baru("hari_libur", "hari_libur harus true atau false")),
        };
        let cakupan = p.wajib("cakupan", lama.map(|l| &l.cakupan), pilihan("cakupan", CAKUPAN))?;
        let bencana_lama = lama.and_then(|l| l.bencana.as_ref());
        let bencana = match badan.get("bencana") {
            None => bencana_lama.cloned(),
            Some(Value::Null) => None,
            Some(v) => Some(baca_bencana(v, bencana_lama)?),
        };
        let isi = Self {
            seri_kode: p.wajib("seri_kode", lama.map(|l| &l.seri_kode), seri_kode)?,
            nama: p.wajib("nama", lama.map(|l| &l.nama), |s| {
                normalize_single_line("nama", s, 3, 160)
            })?,
            deskripsi: p.panjang("deskripsi", lama.map(|l| &l.deskripsi), 4000)?,
            hari_libur,
            tanggal_mulai: p.wajib(
                "tanggal_mulai",
                lama.map(|l| &l.tanggal_mulai),
                tanggal("tanggal_mulai"),
            )?,
            tanggal_selesai: p.opsional(
                "tanggal_selesai",
                lama.and_then(|l| l.tanggal_selesai.as_ref()),
                tanggal("tanggal_selesai"),
            )?,
            tanggal_hijriah: p.opsional(
                "tanggal_hijriah",
                lama.and_then(|l| l.tanggal_hijriah.as_ref()),
                |s| normalize_single_line("tanggal_hijriah", s, 1, 48),
            )?,
            kepastian: p.wajib(
                "kepastian",
                lama.map(|l| &l.kepastian),
                pilihan("kepastian", KEPASTIAN),
            )?,
            diketahui_pada: p.wajib(
                "diketahui_pada",
                lama.map(|l| &l.diketahui_pada),
                tanggal("diketahui_pada"),
            )?,
            kabupaten: if cakupan == "PROVINSI" {
                Vec::new()
            } else {
                p.daftar("kabupaten", lama.map(|l| &l.kabupaten), kabupaten)?
            },
            komoditas: p.daftar("komoditas", lama.map(|l| &l.komoditas), validate_komoditas_kode)?,
            regulasi_id: p.opsional(
                "regulasi_id",
                lama.and_then(|l| l.regulasi_id.as_ref()),
                uuid("regulasi_id"),
            )?,
            url_sumber: p.opsional("url_sumber", lama.and_then(|l| l.url_sumber.as_ref()), |s| {
                validate_safe_url("url_sumber", s, false)
            })?,
            catatan: p.panjang("catatan", lama.map(|l| &l.catatan), 4000)?,
            bencana: if kategori == BENCANA { bencana } else { None },
            kategori,
            cakupan,
        };
        isi.periksa(hari_ini)?;
        Ok(isi)
    }

    /// Rules across fields.
    pub fn periksa(&self, hari_ini: NaiveDate) -> Result<(), GalatIsian> {
        let bencana = self.kategori == BENCANA;
        match self.tanggal_selesai {
            Some(s) if s < self.tanggal_mulai => {
                return Err(GalatIsian::baru(
                    "tanggal_selesai",
                    "tanggal_selesai tidak boleh sebelum tanggal_mulai",
                ));
            }
            Some(s) if !bencana && (s - self.tanggal_mulai).num_days() > MAKS_LAMA_HARI => {
                return Err(GalatIsian::baru(
                    "tanggal_selesai",
                    "peristiwa paling lama satu tahun",
                ));
            }
            None if !bencana => {
                return Err(GalatIsian::baru(
                    "tanggal_selesai",
                    "tanggal_selesai wajib diisi; hanya bencana yang masih berlangsung boleh kosong",
                ));
            }
            _ => {}
        }
        if self.diketahui_pada > hari_ini {
            return Err(GalatIsian::baru(
                "diketahui_pada",
                "diketahui_pada tidak boleh di masa depan: isi tanggal informasi ini diumumkan",
            ));
        }
        if bencana {
            if self.bencana.is_none() {
                return Err(GalatIsian::baru("bencana", "rincian bencana wajib diisi"));
            }
            if self.diketahui_pada < self.tanggal_mulai {
                return Err(GalatIsian::baru(
                    "diketahui_pada",
                    "bencana tidak mungkin diketahui sebelum terjadi",
                ));
            }
            if self.hari_libur {
                return Err(GalatIsian::baru("hari_libur", "bencana bukan hari libur"));
            }
        }
        if WAJIB_REGULASI.contains(&self.kategori.as_str()) && !self.hari_libur {
            return Err(GalatIsian::baru(
                "hari_libur",
                "kategori libur harus ditandai hari libur",
            ));
        }
        if self.cakupan == "KABUPATEN" && self.kabupaten.is_empty() {
            return Err(GalatIsian::baru("kabupaten", "pilih minimal satu kabupaten/kota"));
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    pub(crate) fn badan(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    pub(crate) fn meugang() -> Isian {
        Isian::baca(
            &badan(json!({
                "seri_kode": "meugang_ramadan", "nama": "Meugang Ramadan 1448 H", "kategori": "TRADISI",
                "tanggal_mulai": "2027-02-06", "tanggal_selesai": "2027-02-07", "kepastian": "PERKIRAAN",
                "diketahui_pada": "2026-01-01", "cakupan": "PROVINSI", "komoditas": ["DAG-SPI", "DAG-SPI"],
            })),
            None,
            d("2026-12-23"),
        )
        .unwrap()
    }

    #[test]
    fn a_partial_change_keeps_the_rest_and_null_clears() {
        let m = meugang();
        assert_eq!((m.seri_kode.as_str(), m.hari_libur), ("MEUGANG_RAMADAN", false));
        assert_eq!(m.komoditas, ["DAG-SPI"]);
        let u = Isian::baca(
            &badan(json!({ "versi": 1, "nama": "Meugang puasa", "komoditas": null })),
            Some(&m),
            d("2026-12-23"),
        )
        .unwrap();
        assert_eq!((u.nama.as_str(), u.komoditas.len()), ("Meugang puasa", 0));
        assert_eq!(u.tanggal_mulai, m.tanggal_mulai);
    }

    #[test]
    fn invalid_content_names_the_field() {
        let m = meugang();
        let galat = |v: Value| {
            Isian::baca(&badan(v), Some(&m), d("2026-12-23"))
                .unwrap_err()
                .kolom
        };
        assert_eq!(
            galat(json!({ "tanggal_selesai": "2027-02-01" })),
            "tanggal_selesai"
        );
        assert_eq!(galat(json!({ "tanggal_selesai": null })), "tanggal_selesai");
        assert_eq!(galat(json!({ "diketahui_pada": "2027-01-01" })), "diketahui_pada");
        assert_eq!(galat(json!({ "cakupan": "KABUPATEN" })), "kabupaten");
        assert_eq!(
            galat(json!({ "cakupan": "KABUPATEN", "kabupaten": ["1271"] })),
            "kabupaten"
        );
        assert_eq!(galat(json!({ "kategori": "BENCANA" })), "bencana");
        assert_eq!(galat(json!({ "kategori": "PESTA" })), "kategori");
        assert_eq!(
            galat(json!({ "kategori": "CUTI_BERSAMA", "hari_libur": false })),
            "hari_libur"
        );
        assert_eq!(galat(json!({ "warna": "merah" })), "badan");
        assert_eq!(galat(json!({ "nama": null })), "nama");
        assert_eq!(
            galat(json!({ "url_sumber": "javascript:alert(1)" })),
            "url_sumber"
        );
    }

    #[test]
    fn a_disaster_may_be_open_ended_but_not_known_in_advance() {
        let isi = |tahu: &str| {
            Isian::baca(
                &badan(json!({
                    "seri_kode": "BENCANA_BANJIR", "nama": "Banjir", "kategori": "BENCANA",
                    "tanggal_mulai": "2025-11-27", "tanggal_selesai": null, "kepastian": "DITETAPKAN",
                    "diketahui_pada": tahu, "cakupan": "KABUPATEN", "kabupaten": ["1114", "1106"],
                    "bencana": { "jenis": "BANJIR", "keparahan": "BERAT" },
                })),
                None,
                d("2026-12-23"),
            )
        };
        assert_eq!(isi("2025-11-27").unwrap().kabupaten, ["1106", "1114"]);
        assert_eq!(isi("2025-11-26").unwrap_err().kolom, "diketahui_pada");
    }
}
