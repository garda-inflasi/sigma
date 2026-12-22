//! "Impor data resmi": rows of a CSV/XLSX file of official figures (BPS, BI, Bapanas, Dinas Pangan, DJPb, BPKA) that
//! the browser reads and sends as JSON, one object per row keyed by the header. This module checks and normalises
//! them; the API answers with the errors and a preview and, when every row is valid, upserts them.
//!
//! The browser only helps: every rule (formats, ranges, master codes, duplicate keys) is applied here. A cell is
//! the text of the cell (already trimmed) or a number; an empty cell is `""`.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

use chrono::{Datelike, NaiveDate};
use kernel::{
    KernelError, normalize_single_line, parse_decimal_text, reject_unsafe_chars, validate_code,
    validate_iso_date, validate_komoditas_kode, validate_month, validate_wilayah_kode,
};
use serde::Serialize;
use serde_json::{Map, Value};

/// Rows of one file at most.
pub const MAKS_BARIS: usize = 5000;
/// Errors sent back at most; the count of invalid rows is always complete.
pub const MAKS_GALAT: usize = 200;
/// Normalised rows shown before writing.
pub const MAKS_PRATINJAU: usize = 50;
/// Code of the province (Aceh) among the region codes.
pub const PROVINSI: &str = "11";
/// File row of the first data row: row 1 is the header.
const BARIS_PERTAMA: usize = 2;
/// First year an official figure may describe.
const TAHUN_AWAL: i32 = 2000;
/// Largest tonnage `NUMERIC(12,1)` holds with room to spare.
const MAKS_TON: f64 = 10_000_000_000.0;
/// Largest rupiah amount accepted (one quadrillion).
const MAKS_RUPIAH: i64 = 1_000_000_000_000_000;

/// What one import fills: the path segment `{jenis}` and its table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Jenis {
    Inflasi,
    Andil,
    NeracaPangan,
    NeracaWilayah,
    RuangFiskal,
}

impl Jenis {
    /// In the order of the summary (and of the tabs of the page).
    pub const SEMUA: [Self; 5] = [
        Self::Inflasi,
        Self::Andil,
        Self::NeracaPangan,
        Self::NeracaWilayah,
        Self::RuangFiskal,
    ];

    pub fn dari_segmen(segmen: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|j| j.segmen() == segmen)
    }

    pub fn segmen(self) -> &'static str {
        match self {
            Self::Inflasi => "inflasi",
            Self::Andil => "andil",
            Self::NeracaPangan => "neraca-pangan",
            Self::NeracaWilayah => "neraca-wilayah",
            Self::RuangFiskal => "ruang-fiskal",
        }
    }

    pub fn tabel(self) -> &'static str {
        match self {
            Self::Inflasi => "inflasi_bulanan",
            Self::Andil => "andil_inflasi",
            Self::NeracaPangan => "neraca_pangan",
            Self::NeracaWilayah => "neraca_wilayah",
            Self::RuangFiskal => "ruang_fiskal",
        }
    }

    /// Who may publish these figures. `DEMO` never comes through an import.
    pub fn sumber_sah(self) -> &'static [&'static str] {
        match self {
            Self::Inflasi | Self::Andil => &["BPS", "BI"],
            Self::NeracaPangan | Self::NeracaWilayah => &["BAPANAS", "DINAS", "BPS"],
            Self::RuangFiskal => &["DJPB", "BPKA"],
        }
    }

    pub fn kolom_wajib(self) -> &'static [&'static str] {
        match self {
            Self::Inflasi => &[
                "wilayah_kode",
                "periode",
                "ihk",
                "inflasi_mtm",
                "inflasi_yoy",
                "inflasi_ytd",
            ],
            Self::Andil => &[
                "wilayah_kode",
                "periode",
                "komoditas_kode",
                "andil",
                "inflasi_pct",
            ],
            Self::NeracaPangan => &[
                "wilayah_kode",
                "komoditas_kode",
                "periode",
                "produksi_ton",
                "konsumsi_ton",
            ],
            Self::NeracaWilayah => &[
                "kabupaten_kode",
                "komoditas_kode",
                "periode",
                "surplus_defisit_ton",
            ],
            Self::RuangFiskal => &["tahun", "instrumen", "pagu", "realisasi", "per_tanggal"],
        }
    }

    pub fn kolom_opsional(self) -> &'static [&'static str] {
        match self {
            Self::Inflasi | Self::Andil => &[],
            Self::NeracaPangan => &["stok_ton"],
            Self::NeracaWilayah => &["delta_harga_pct"],
            Self::RuangFiskal => &["kode"],
        }
    }

    /// The source of the request, or a refusal that lists the allowed ones.
    pub fn sumber(self, raw: &str) -> Result<&'static str, KernelError> {
        reject_unsafe_chars("sumber", raw, false)?;
        let s = raw.trim().to_ascii_uppercase();
        self.sumber_sah()
            .iter()
            .copied()
            .find(|v| *v == s)
            .ok_or_else(|| {
                KernelError::Validation(format!(
                    "sumber tidak sah untuk {}; pilih {}",
                    self.segmen(),
                    self.sumber_sah().join(", ")
                ))
            })
    }
}

/// Codes of the master tables a row may name: the regencies of Aceh and the commodities.
#[derive(Debug, Clone, Default)]
pub struct Master {
    pub kabupaten: HashSet<String>,
    pub komoditas: HashSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inflasi {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub ihk: f64,
    pub inflasi_mtm: f64,
    pub inflasi_yoy: f64,
    pub inflasi_ytd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Andil {
    pub wilayah_kode: String,
    pub periode: NaiveDate,
    pub komoditas_kode: String,
    pub andil: f64,
    pub inflasi_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NeracaPangan {
    pub wilayah_kode: String,
    pub komoditas_kode: String,
    pub periode: NaiveDate,
    pub produksi_ton: f64,
    pub konsumsi_ton: f64,
    pub stok_ton: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NeracaWilayah {
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub periode: NaiveDate,
    pub surplus_defisit_ton: f64,
    pub delta_harga_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuangFiskal {
    pub tahun: i32,
    pub instrumen: String,
    pub pagu: i64,
    pub realisasi: i64,
    pub per_tanggal: NaiveDate,
    pub kode: Option<String>,
}

/// Valid rows of one kind, in file order.
#[derive(Debug, Clone, PartialEq)]
pub enum DataImpor {
    Inflasi(Vec<Inflasi>),
    Andil(Vec<Andil>),
    NeracaPangan(Vec<NeracaPangan>),
    NeracaWilayah(Vec<NeracaWilayah>),
    RuangFiskal(Vec<RuangFiskal>),
}

impl DataImpor {
    fn kosong(jenis: Jenis) -> Self {
        match jenis {
            Jenis::Inflasi => Self::Inflasi(Vec::new()),
            Jenis::Andil => Self::Andil(Vec::new()),
            Jenis::NeracaPangan => Self::NeracaPangan(Vec::new()),
            Jenis::NeracaWilayah => Self::NeracaWilayah(Vec::new()),
            Jenis::RuangFiskal => Self::RuangFiskal(Vec::new()),
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Inflasi(v) => v.len(),
            Self::Andil(v) => v.len(),
            Self::NeracaPangan(v) => v.len(),
            Self::NeracaWilayah(v) => v.len(),
            Self::RuangFiskal(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The first `n` rows as JSON with native types (numbers, ISO dates).
    pub fn pratinjau(&self, n: usize) -> Vec<Value> {
        fn json<T: Serialize>(v: &[T], n: usize) -> Vec<Value> {
            v.iter()
                .take(n)
                .filter_map(|x| serde_json::to_value(x).ok())
                .collect()
        }
        match self {
            Self::Inflasi(v) => json(v, n),
            Self::Andil(v) => json(v, n),
            Self::NeracaPangan(v) => json(v, n),
            Self::NeracaWilayah(v) => json(v, n),
            Self::RuangFiskal(v) => json(v, n),
        }
    }
}

/// One problem of one file row; `kolom` is `None` for a problem of the whole row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Galat {
    pub baris: usize,
    pub kolom: Option<String>,
    pub pesan: String,
}

/// Outcome of checking a file.
#[derive(Debug, Clone, PartialEq)]
pub struct Pemeriksaan {
    /// Rows without any problem.
    pub data: DataImpor,
    /// File row of each row of `data`.
    pub nomor: Vec<usize>,
    /// The first [`MAKS_GALAT`] problems.
    pub galat: Vec<Galat>,
    /// Rows with at least one problem.
    pub baris_tidak_valid: usize,
}

impl Pemeriksaan {
    pub fn valid(&self) -> bool {
        self.baris_tidak_valid == 0
    }

    /// Marks the `i`-th row of `data` invalid for a reason found outside this module (e.g. in the database). The
    /// row stays in `data` but the file is no longer valid.
    pub fn tolak(&mut self, i: usize, kolom: &str, pesan: impl Into<String>) {
        let Some(&baris) = self.nomor.get(i) else { return };
        self.baris_tidak_valid += 1;
        if self.galat.len() < MAKS_GALAT {
            self.galat.push(Galat {
                baris,
                kolom: Some(kolom.to_string()),
                pesan: pesan.into(),
            });
            self.galat.sort_by_key(|g| g.baris);
        }
    }
}

/// Check every row of a file of `jenis`. `hari_ini` is today in Aceh: no period or date may lie after it (the
/// current month is allowed).
pub fn periksa(
    jenis: Jenis,
    baris: &[Map<String, Value>],
    master: &Master,
    hari_ini: NaiveDate,
) -> Pemeriksaan {
    let mut hasil = Pemeriksaan {
        data: DataImpor::kosong(jenis),
        nomor: Vec::new(),
        galat: Vec::new(),
        baris_tidak_valid: 0,
    };
    let mut kunci_dipakai: HashMap<String, usize> = HashMap::new();
    let mut kode_dipakai: HashMap<String, usize> = HashMap::new();
    for (i, isi) in baris.iter().enumerate() {
        let mut b = Baris {
            isi,
            nomor: i + BARIS_PERTAMA,
            galat: Vec::new(),
            master,
            hari_ini,
        };
        let terurai = b.urai(jenis);
        if let Some(t) = &terurai {
            let kunci = t.kunci();
            if let Some(pertama) = kunci_dipakai.get(&kunci) {
                b.galat_baris(format!("kunci ganda dengan baris {pertama}"));
            } else {
                kunci_dipakai.insert(kunci, b.nomor);
            }
            if let Baru::RuangFiskal(RuangFiskal { kode: Some(kode), .. }) = t {
                match kode_dipakai.get(kode) {
                    Some(pertama) => b.galat_kolom("kode", format!("kode ganda dengan baris {pertama}")),
                    None => {
                        kode_dipakai.insert(kode.clone(), b.nomor);
                    }
                }
            }
        }
        match terurai {
            Some(t) if b.galat.is_empty() => {
                hasil.data.tambah(t);
                hasil.nomor.push(b.nomor);
            }
            _ => {
                hasil.baris_tidak_valid += 1;
                let ruang = MAKS_GALAT.saturating_sub(hasil.galat.len());
                hasil.galat.extend(b.galat.into_iter().take(ruang));
            }
        }
    }
    hasil
}

/// One checked row before it joins the others.
enum Baru {
    Inflasi(Inflasi),
    Andil(Andil),
    NeracaPangan(NeracaPangan),
    NeracaWilayah(NeracaWilayah),
    RuangFiskal(RuangFiskal),
}

impl Baru {
    /// Natural key of the table, as text.
    fn kunci(&self) -> String {
        match self {
            Self::Inflasi(x) => format!("{}|{}", x.wilayah_kode, x.periode),
            Self::Andil(x) => format!("{}|{}|{}", x.periode, x.wilayah_kode, x.komoditas_kode),
            Self::NeracaPangan(x) => format!("{}|{}|{}", x.komoditas_kode, x.wilayah_kode, x.periode),
            Self::NeracaWilayah(x) => format!("{}|{}|{}", x.komoditas_kode, x.kabupaten_kode, x.periode),
            Self::RuangFiskal(x) => format!("{}|{}|{}", x.tahun, x.instrumen, x.per_tanggal),
        }
    }
}

impl DataImpor {
    fn tambah(&mut self, baru: Baru) {
        match (self, baru) {
            (Self::Inflasi(v), Baru::Inflasi(x)) => v.push(x),
            (Self::Andil(v), Baru::Andil(x)) => v.push(x),
            (Self::NeracaPangan(v), Baru::NeracaPangan(x)) => v.push(x),
            (Self::NeracaWilayah(v), Baru::NeracaWilayah(x)) => v.push(x),
            (Self::RuangFiskal(v), Baru::RuangFiskal(x)) => v.push(x),
            // `urai` only makes rows of the kind being checked.
            _ => {}
        }
    }
}

/// Cells of one file row and the problems found so far.
struct Baris<'a> {
    isi: &'a Map<String, Value>,
    nomor: usize,
    galat: Vec<Galat>,
    master: &'a Master,
    hari_ini: NaiveDate,
}

impl Baris<'_> {
    fn galat_kolom(&mut self, kolom: &str, pesan: impl Into<String>) {
        self.galat.push(Galat {
            baris: self.nomor,
            kolom: Some(kolom.to_string()),
            pesan: pesan.into(),
        });
    }

    fn galat_baris(&mut self, pesan: impl Into<String>) {
        self.galat.push(Galat {
            baris: self.nomor,
            kolom: None,
            pesan: pesan.into(),
        });
    }

    fn dari_kernel(&mut self, kolom: &str, e: KernelError) {
        let pesan = match e {
            KernelError::Validation(m) => m,
            _ => "tidak valid".to_string(),
        };
        self.galat_kolom(kolom, pesan);
    }

    /// Text of a cell; a number becomes its text. `None` (with a problem when `wajib`) when empty.
    fn teks(&mut self, kolom: &str, wajib: bool) -> Option<String> {
        let teks = match self.isi.get(kolom) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            Some(_) => {
                self.galat_kolom(kolom, "harus teks atau angka");
                return None;
            }
        };
        if teks.is_empty() {
            if wajib {
                self.galat_kolom(kolom, "wajib diisi");
            }
            return None;
        }
        if let Err(e) = reject_unsafe_chars(kolom, &teks, false) {
            self.dari_kernel(kolom, e);
            return None;
        }
        Some(teks)
    }

    /// Decimal of a cell within `rentang`; `wajib` as in [`Self::teks`].
    fn angka(&mut self, kolom: &str, wajib: bool, rentang: RangeInclusive<f64>, batas: &str) -> Option<f64> {
        let nilai = match self.isi.get(kolom) {
            Some(Value::Number(n)) => match n.as_f64().filter(|v| v.is_finite()) {
                Some(v) => v,
                None => {
                    self.galat_kolom(kolom, "bukan angka");
                    return None;
                }
            },
            _ => {
                let teks = self.teks(kolom, wajib)?;
                match parse_decimal_text(kolom, &teks) {
                    Ok(v) => v,
                    Err(e) => {
                        self.dari_kernel(kolom, e);
                        return None;
                    }
                }
            }
        };
        if !rentang.contains(&nilai) {
            self.galat_kolom(kolom, format!("harus {batas}"));
            return None;
        }
        Some(nilai)
    }

    /// Whole rupiah amount: digits only, no thousands separators.
    fn rupiah(&mut self, kolom: &str) -> Option<i64> {
        const PESAN: &str = "harus bilangan bulat rupiah tanpa pemisah ribuan";
        let nilai = match self.isi.get(kolom) {
            Some(Value::Number(n)) => n.as_i64().or_else(|| {
                n.as_f64()
                    .filter(|v| v.is_finite() && v.fract() == 0.0 && v.abs() < 9.0e15)
                    .map(|v| v as i64)
            }),
            _ => {
                let teks = self.teks(kolom, true)?;
                if teks.len() <= 18 && teks.bytes().all(|b| b.is_ascii_digit()) {
                    teks.parse::<i64>().ok()
                } else {
                    None
                }
            }
        };
        let Some(nilai) = nilai else {
            self.galat_kolom(kolom, PESAN);
            return None;
        };
        if !(0..=MAKS_RUPIAH).contains(&nilai) {
            self.galat_kolom(kolom, format!("harus di antara 0 dan {MAKS_RUPIAH}"));
            return None;
        }
        Some(nilai)
    }

    /// Month of the figure, as its first day; not after the current month.
    fn periode(&mut self, kolom: &str) -> Option<NaiveDate> {
        let teks = self.teks(kolom, true)?;
        let bulan = match validate_month(kolom, &teks) {
            Ok(b) => b,
            Err(e) => {
                self.dari_kernel(kolom, e);
                return None;
            }
        };
        let bulan_ini = self.hari_ini.with_day(1).unwrap_or(self.hari_ini);
        if bulan.year() < TAHUN_AWAL || bulan > bulan_ini {
            self.galat_kolom(kolom, format!("harus antara {TAHUN_AWAL}-01 dan bulan berjalan"));
            return None;
        }
        Some(bulan)
    }

    fn tanggal(&mut self, kolom: &str) -> Option<NaiveDate> {
        let teks = self.teks(kolom, true)?;
        let tanggal = match validate_iso_date(kolom, &teks) {
            Ok(t) => t,
            Err(e) => {
                self.dari_kernel(kolom, e);
                return None;
            }
        };
        if tanggal.year() < TAHUN_AWAL || tanggal > self.hari_ini {
            self.galat_kolom(kolom, format!("harus antara {TAHUN_AWAL}-01-01 dan hari ini"));
            return None;
        }
        Some(tanggal)
    }

    fn tahun(&mut self, kolom: &str) -> Option<i32> {
        let teks = self.teks(kolom, true)?;
        let maks = self.hari_ini.year() + 1;
        match teks.parse::<i32>() {
            Ok(t) if teks.len() == 4 && (TAHUN_AWAL..=maks).contains(&t) => Some(t),
            _ => {
                self.galat_kolom(
                    kolom,
                    format!("harus tahun 4 digit antara {TAHUN_AWAL} dan {maks}"),
                );
                None
            }
        }
    }

    /// `11` (the province) or a regency of the master.
    fn wilayah(&mut self, kolom: &str) -> Option<String> {
        let teks = self.teks(kolom, true)?;
        match validate_wilayah_kode(&teks) {
            Ok(kode) if kode == PROVINSI || (kode.len() == 4 && self.master.kabupaten.contains(&kode)) => {
                Some(kode)
            }
            Ok(_) => {
                self.galat_kolom(
                    kolom,
                    "harus 11 (Provinsi Aceh) atau kode kab/kota 4 digit yang ada di master",
                );
                None
            }
            Err(e) => {
                self.dari_kernel(kolom, e);
                None
            }
        }
    }

    fn kabupaten(&mut self, kolom: &str) -> Option<String> {
        let teks = self.teks(kolom, true)?;
        match validate_wilayah_kode(&teks) {
            Ok(kode) if kode.len() == 4 && self.master.kabupaten.contains(&kode) => Some(kode),
            Ok(_) => {
                self.galat_kolom(kolom, "harus kode kab/kota 4 digit yang ada di master");
                None
            }
            Err(e) => {
                self.dari_kernel(kolom, e);
                None
            }
        }
    }

    fn komoditas(&mut self, kolom: &str) -> Option<String> {
        let teks = self.teks(kolom, true)?;
        // Codes are matched without regard to case and stored as the master writes them.
        let dikenal = |kode: &str| {
            self.master
                .komoditas
                .iter()
                .find(|k| k.eq_ignore_ascii_case(kode))
                .cloned()
        };
        match validate_komoditas_kode(&teks) {
            Ok(kode) if dikenal(&kode).is_some() => dikenal(&kode),
            Ok(_) => {
                self.galat_kolom(kolom, "kode komoditas tidak ada di master");
                None
            }
            Err(e) => {
                self.dari_kernel(kolom, e);
                None
            }
        }
    }

    /// Every cell of the row is read, so one pass reports all its problems.
    fn urai(&mut self, jenis: Jenis) -> Option<Baru> {
        const INFLASI: RangeInclusive<f64> = -50.0..=50.0;
        const INFLASI_TEKS: &str = "di antara -50 dan 50";
        match jenis {
            Jenis::Inflasi => {
                let wilayah_kode = self.wilayah("wilayah_kode");
                let periode = self.periode("periode");
                let ihk = self.angka("ihk", true, 0.0..=1000.0, "lebih dari 0 dan paling besar 1000");
                let ihk = ihk.filter(|v| *v > 0.0).or_else(|| {
                    if ihk.is_some() {
                        self.galat_kolom("ihk", "harus lebih dari 0 dan paling besar 1000");
                    }
                    None
                });
                let inflasi_mtm = self.angka("inflasi_mtm", true, INFLASI, INFLASI_TEKS);
                let inflasi_yoy = self.angka("inflasi_yoy", true, INFLASI, INFLASI_TEKS);
                let inflasi_ytd = self.angka("inflasi_ytd", true, INFLASI, INFLASI_TEKS);
                Some(Baru::Inflasi(Inflasi {
                    wilayah_kode: wilayah_kode?,
                    periode: periode?,
                    ihk: ihk?,
                    inflasi_mtm: inflasi_mtm?,
                    inflasi_yoy: inflasi_yoy?,
                    inflasi_ytd: inflasi_ytd?,
                }))
            }
            Jenis::Andil => {
                let wilayah_kode = self.wilayah("wilayah_kode");
                let periode = self.periode("periode");
                let komoditas_kode = self.komoditas("komoditas_kode");
                let andil = self.angka("andil", true, -20.0..=20.0, "di antara -20 dan 20");
                let inflasi_pct = self.angka("inflasi_pct", true, INFLASI, INFLASI_TEKS);
                Some(Baru::Andil(Andil {
                    wilayah_kode: wilayah_kode?,
                    periode: periode?,
                    komoditas_kode: komoditas_kode?,
                    andil: andil?,
                    inflasi_pct: inflasi_pct?,
                }))
            }
            Jenis::NeracaPangan => {
                let wilayah_kode = self.wilayah("wilayah_kode");
                let komoditas_kode = self.komoditas("komoditas_kode");
                let periode = self.periode("periode");
                let produksi_ton = self.angka("produksi_ton", true, 0.0..=MAKS_TON, "0 atau lebih (ton)");
                let konsumsi_ton = self.angka("konsumsi_ton", true, 0.0..=MAKS_TON, "lebih dari 0 (ton)");
                let konsumsi_ton = konsumsi_ton.filter(|v| *v > 0.0).or_else(|| {
                    if konsumsi_ton.is_some() {
                        self.galat_kolom("konsumsi_ton", "harus lebih dari 0 (ton)");
                    }
                    None
                });
                let ada_stok = self
                    .isi
                    .get("stok_ton")
                    .is_some_and(|v| !matches!(v, Value::Null))
                    && self
                        .isi
                        .get("stok_ton")
                        .and_then(Value::as_str)
                        .is_none_or(|s| !s.trim().is_empty());
                let stok_ton = if ada_stok {
                    Some(self.angka("stok_ton", false, 0.0..=MAKS_TON, "0 atau lebih (ton)"))
                } else {
                    None
                };
                if stok_ton == Some(None) {
                    return None;
                }
                Some(Baru::NeracaPangan(NeracaPangan {
                    wilayah_kode: wilayah_kode?,
                    komoditas_kode: komoditas_kode?,
                    periode: periode?,
                    produksi_ton: produksi_ton?,
                    konsumsi_ton: konsumsi_ton?,
                    stok_ton: stok_ton.flatten(),
                }))
            }
            Jenis::NeracaWilayah => {
                let kabupaten_kode = self.kabupaten("kabupaten_kode");
                let komoditas_kode = self.komoditas("komoditas_kode");
                let periode = self.periode("periode");
                let surplus_defisit_ton = self.angka(
                    "surplus_defisit_ton",
                    true,
                    -10_000_000.0..=10_000_000.0,
                    "di antara -10.000.000 dan 10.000.000 (ton)",
                );
                let kosong = self.isi.get("delta_harga_pct").is_none_or(|v| match v {
                    Value::Null => true,
                    Value::String(s) => s.trim().is_empty(),
                    _ => false,
                });
                let delta_harga_pct = if kosong {
                    Some(0.0)
                } else {
                    self.angka(
                        "delta_harga_pct",
                        false,
                        -100.0..=1000.0,
                        "di antara -100 dan 1000",
                    )
                };
                Some(Baru::NeracaWilayah(NeracaWilayah {
                    kabupaten_kode: kabupaten_kode?,
                    komoditas_kode: komoditas_kode?,
                    periode: periode?,
                    surplus_defisit_ton: surplus_defisit_ton?,
                    delta_harga_pct: delta_harga_pct?,
                }))
            }
            Jenis::RuangFiskal => {
                let tahun = self.tahun("tahun");
                let instrumen = self.teks("instrumen", true).and_then(|t| {
                    normalize_single_line("instrumen", &t, 1, 255)
                        .map_err(|e| self.dari_kernel("instrumen", e))
                        .ok()
                });
                let pagu = self.rupiah("pagu").filter(|v| *v > 0).or_else(|| {
                    if !self.galat.iter().any(|g| g.kolom.as_deref() == Some("pagu")) {
                        self.galat_kolom("pagu", "harus lebih dari 0");
                    }
                    None
                });
                let realisasi = self.rupiah("realisasi");
                let per_tanggal = self.tanggal("per_tanggal");
                let kode = self.teks("kode", false).and_then(|t| {
                    validate_code("kode", &t, 1, 64)
                        .map_err(|e| self.dari_kernel("kode", e))
                        .ok()
                });
                let gagal_kode = self.galat.iter().any(|g| g.kolom.as_deref() == Some("kode"));
                if let (Some(p), Some(r)) = (pagu, realisasi)
                    && r > p
                {
                    self.galat_kolom("realisasi", "tidak boleh melebihi pagu");
                    return None;
                }
                if gagal_kode {
                    return None;
                }
                Some(Baru::RuangFiskal(RuangFiskal {
                    tahun: tahun?,
                    instrumen: instrumen?,
                    pagu: pagu?,
                    realisasi: realisasi?,
                    per_tanggal: per_tanggal?,
                    kode,
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn master() -> Master {
        Master {
            kabupaten: ["1171", "1106"].into_iter().map(String::from).collect(),
            komoditas: ["BRS-MED", "CBM-KRT"].into_iter().map(String::from).collect(),
        }
    }

    fn hari_ini() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 22).unwrap()
    }

    fn baris(v: Value) -> Vec<Map<String, Value>> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_object().unwrap().clone())
            .collect()
    }

    fn galat(p: &Pemeriksaan) -> Vec<(usize, Option<&str>)> {
        p.galat.iter().map(|g| (g.baris, g.kolom.as_deref())).collect()
    }

    #[test]
    fn path_segments_sources_and_columns() {
        assert_eq!(Jenis::dari_segmen("neraca-wilayah"), Some(Jenis::NeracaWilayah));
        assert_eq!(Jenis::dari_segmen("neraca_wilayah"), None);
        assert_eq!(Jenis::Inflasi.sumber(" bps ").unwrap(), "BPS");
        assert!(Jenis::Inflasi.sumber("DEMO").is_err());
        assert!(Jenis::RuangFiskal.sumber("BPS").is_err());
        assert_eq!(Jenis::NeracaPangan.sumber("DINAS").unwrap(), "DINAS");
        assert_eq!(Jenis::RuangFiskal.sumber("BPKA").unwrap(), "BPKA");
        assert!(
            Jenis::SEMUA
                .iter()
                .all(|j| Jenis::dari_segmen(j.segmen()) == Some(*j))
        );
    }

    #[test]
    fn inflation_rows_are_normalised_and_every_problem_is_reported() {
        let p = periksa(
            Jenis::Inflasi,
            &baris(json!([
                { "wilayah_kode": "11", "periode": "2026-11", "ihk": "108,52", "inflasi_mtm": "0.31",
                  "inflasi_yoy": 2.14, "inflasi_ytd": "1,97" },
                { "wilayah_kode": 1171, "periode": "2026-10-15", "ihk": 107, "inflasi_mtm": "-0,2",
                  "inflasi_yoy": "1.8", "inflasi_ytd": "1.5", "kolom_lain": "abaikan" },
                { "wilayah_kode": "1199", "periode": "2027-01", "ihk": "0", "inflasi_mtm": "1.234,5",
                  "inflasi_yoy": "75", "inflasi_ytd": "" },
                { "wilayah_kode": "11", "periode": "2026-11-01", "ihk": "108", "inflasi_mtm": "0",
                  "inflasi_yoy": "0", "inflasi_ytd": "0" }
            ])),
            &master(),
            hari_ini(),
        );
        assert_eq!(p.baris_tidak_valid, 2);
        assert!(!p.valid());
        assert_eq!(
            galat(&p),
            [
                (4, Some("wilayah_kode")),
                (4, Some("periode")),
                (4, Some("ihk")),
                (4, Some("inflasi_mtm")),
                (4, Some("inflasi_yoy")),
                (4, Some("inflasi_ytd")),
                (5, None),
            ]
        );
        assert_eq!(p.galat[6].pesan, "kunci ganda dengan baris 2");
        assert_eq!(p.galat[5].pesan, "wajib diisi");
        assert_eq!(
            p.data.pratinjau(10),
            [
                json!({ "wilayah_kode": "11", "periode": "2026-11-01", "ihk": 108.52, "inflasi_mtm": 0.31,
                        "inflasi_yoy": 2.14, "inflasi_ytd": 1.97 }),
                json!({ "wilayah_kode": "1171", "periode": "2026-10-01", "ihk": 107.0, "inflasi_mtm": -0.2,
                        "inflasi_yoy": 1.8, "inflasi_ytd": 1.5 }),
            ]
        );
    }

    #[test]
    fn balances_and_fiscal_rows_follow_their_ranges() {
        let p = periksa(
            Jenis::NeracaPangan,
            &baris(json!([
                { "wilayah_kode": "11", "komoditas_kode": "BRS-MED", "periode": "2026-11", "produksi_ton": "152000",
                  "konsumsi_ton": "98500", "stok_ton": "" },
                { "wilayah_kode": "11", "komoditas_kode": "XXX", "periode": "2026-11", "produksi_ton": "-1",
                  "konsumsi_ton": "0", "stok_ton": "abc" }
            ])),
            &master(),
            hari_ini(),
        );
        assert_eq!(p.data.len(), 1);
        assert_eq!(p.data.pratinjau(1)[0]["stok_ton"], Value::Null);
        assert_eq!(
            galat(&p),
            [
                (3, Some("komoditas_kode")),
                (3, Some("produksi_ton")),
                (3, Some("konsumsi_ton")),
                (3, Some("stok_ton"))
            ]
        );

        let p = periksa(
            Jenis::NeracaWilayah,
            &baris(json!([
                { "kabupaten_kode": "1171", "komoditas_kode": "CBM-KRT", "periode": "2026-11",
                  "surplus_defisit_ton": "-120,5" },
                { "kabupaten_kode": "11", "komoditas_kode": "CBM-KRT", "periode": "2026-11",
                  "surplus_defisit_ton": "5", "delta_harga_pct": "2000" }
            ])),
            &master(),
            hari_ini(),
        );
        assert_eq!(p.data.pratinjau(1)[0]["delta_harga_pct"], json!(0.0));
        assert_eq!(
            galat(&p),
            [(3, Some("kabupaten_kode")), (3, Some("delta_harga_pct"))]
        );

        let p = periksa(
            Jenis::RuangFiskal,
            &baris(json!([
                { "tahun": "2026", "instrumen": "Operasi pasar murah", "pagu": "1250000000", "realisasi": 830000000,
                  "per_tanggal": "2026-12-15", "kode": "OPM" },
                { "tahun": 2026, "instrumen": "BTT", "pagu": "1.250.000", "realisasi": "5", "per_tanggal": "2026-12-31",
                  "kode": "OPM" },
                { "tahun": "26", "instrumen": "Subsidi", "pagu": "100", "realisasi": "200", "per_tanggal": "2026-12-01" },
                { "tahun": "2026", "instrumen": "Lain", "pagu": "100", "realisasi": "50", "per_tanggal": "2026-12-01",
                  "kode": "OPM" }
            ])),
            &master(),
            hari_ini(),
        );
        assert_eq!((p.data.len(), p.nomor.as_slice()), (1, [2].as_slice()));
        assert_eq!(
            galat(&p),
            [
                (3, Some("pagu")),
                (3, Some("per_tanggal")),
                (4, Some("tahun")),
                (4, Some("realisasi")),
                (5, Some("kode")),
            ]
        );

        let mut p = periksa(
            Jenis::RuangFiskal,
            &baris(json!([
                { "tahun": "2026", "instrumen": "BTT", "pagu": "100", "realisasi": "0", "per_tanggal": "2026-12-01" },
                { "tahun": "2026", "instrumen": "OPM", "pagu": "100", "realisasi": "0", "per_tanggal": "2026-12-01",
                  "kode": "OPM" }
            ])),
            &master(),
            hari_ini(),
        );
        assert!(p.valid());
        p.tolak(1, "kode", "kode sudah dipakai");
        assert_eq!((p.valid(), galat(&p)), (false, vec![(3, Some("kode"))]));
    }

    #[test]
    fn errors_are_capped_but_invalid_rows_are_all_counted() {
        let isi: Vec<Value> = (0..300).map(|_| json!({ "wilayah_kode": "11" })).collect();
        let p = periksa(Jenis::Andil, &baris(Value::Array(isi)), &master(), hari_ini());
        assert_eq!((p.galat.len(), p.baris_tidak_valid), (MAKS_GALAT, 300));
        assert!(p.data.is_empty());
    }
}
