//! Which projection a reader sees, and what they must know about it: how old its data is, which model produced it,
//! the observed prices beside it and why the price is expected to move.
//!
//! The newest data wins. Seed data (`DEMO`) is shown only when nothing else exists, and a projection whose last real
//! observation is more than a week old always says so. Everything read from the ML worker is checked here, so a broken
//! row never reaches the page as a reversed interval or a non-positive price.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::proyeksi::{Faktor, TitikProyeksi};

/// A projection whose last real observation is older than this many days is stale.
pub const AMBANG_BASI_HARI: i64 = 7;
/// Observed prices shown beside a projection.
pub const SERI_SUMBER_HARI: u64 = 90;

pub const DATA_BASI: &str = "DATA_BASI";
pub const DATA_DEMO: &str = "DATA_DEMO";
/// The chosen model could not be used, so the last price replaced it.
pub const FALLBACK_BASELINE: &str = "FALLBACK_BASELINE";
/// Holding the last price is the method that tested best.
pub const HARGA_TERAKHIR: &str = "HARGA_TERAKHIR";
/// The line follows the blend of all models, because none of them beat the last price.
pub const MODEL_GABUNGAN: &str = "MODEL_GABUNGAN";
pub const MODEL_TERTINGGAL: &str = "MODEL_TERTINGGAL";
pub const INTERVAL_DIPERBAIKI: &str = "INTERVAL_DIPERBAIKI";
pub const NILAI_TIDAK_VALID: &str = "NILAI_TIDAK_VALID";
pub const CUTOFF_TIDAK_DIKETAHUI: &str = "CUTOFF_TIDAK_DIKETAHUI";

const KELOMPOK: [&str; 8] =
    ["CUACA", "NERACA", "LOGISTIK", "TETANGGA", "LAPANGAN", "TREN", "KALENDER", "MAKRO"];
const MAKS_BUKTI: usize = 8;

/// Where a projection comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asal {
    /// Seed data, shown only when nothing else exists.
    Demo,
    /// The newest published ML cycle.
    SiklusMl,
    /// A registry model promoted to production.
    Model,
}

impl Asal {
    /// `sumber` of a registry row or projection; anything unknown is a real model.
    pub fn dari_sumber(sumber: &str) -> Self {
        match sumber.trim().to_ascii_uppercase().as_str() {
            "DEMO" => Self::Demo,
            "SIKLUS_ML" => Self::SiklusMl,
            _ => Self::Model,
        }
    }

    pub fn kode(self) -> &'static str {
        match self {
            Self::Demo => "DEMO",
            Self::SiklusMl => "SIKLUS_ML",
            Self::Model => "MODEL",
        }
    }
}

/// Index of the projection to show among `(origin, last real observation)` pairs: the newest observation wins, a
/// known day beats an unknown one, and seed data wins only when it is alone. On a tie the promoted registry model
/// wins over the cycle, and the earlier entry over a later one.
pub fn pilih_terbaru(kandidat: &[(Asal, Option<NaiveDate>)]) -> Option<usize> {
    let kunci = |(asal, cutoff): &(Asal, Option<NaiveDate>)| (*asal != Asal::Demo, *cutoff, *asal);
    let mut pilihan: Option<usize> = None;
    for (i, k) in kandidat.iter().enumerate() {
        if pilihan.is_none_or(|p| kunci(k) > kunci(&kandidat[p])) {
            pilihan = Some(i);
        }
    }
    pilihan
}

/// Whole days between the last observation and today, never negative (a cutoff in the future is as new as it gets).
pub fn umur_hari(cutoff: Option<NaiveDate>, hari_ini: NaiveDate) -> Option<i64> {
    cutoff.map(|c| (hari_ini - c).num_days().max(0))
}

pub fn basi(umur: Option<i64>) -> bool {
    umur.is_some_and(|u| u > AMBANG_BASI_HARI)
}

pub use kernel::waktu::tanggal_id;

/// A quality note the reader must see beside the projection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Peringatan {
    pub kode: String,
    pub pesan: String,
}

impl Peringatan {
    pub fn baru(kode: &str, pesan: impl Into<String>) -> Self {
        Self { kode: kode.into(), pesan: pesan.into() }
    }
}

/// Notes written by the worker; anything without a code is dropped.
pub fn peringatan_dari_json(v: &Value) -> Vec<Peringatan> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let kode = p["kode"].as_str().map(str::trim).filter(|k| !k.is_empty())?;
            let pesan = p["pesan"].as_str().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(kode);
            Some(Peringatan::baru(kode, pesan))
        })
        .collect()
}

/// Stale data first, then the order in which the notes were found; one note per code.
pub fn rapikan_peringatan(peringatan: Vec<Peringatan>) -> Vec<Peringatan> {
    let mut hasil: Vec<Peringatan> = Vec::with_capacity(peringatan.len());
    for p in peringatan {
        if !hasil.iter().any(|h| h.kode == p.kode) {
            hasil.push(p);
        }
    }
    hasil.sort_by_key(|p| p.kode != DATA_BASI);
    hasil
}

/// One observed price of the crawled sources.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitikCrawler {
    pub tanggal: NaiveDate,
    pub nilai: i64,
    pub sumber: String,
}

/// One day of validated field-team prices: their average and how many entries it took.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitikLapangan {
    pub tanggal: NaiveDate,
    pub nilai: i64,
    pub n: i64,
}

fn harga_valid(v: f64) -> Option<i64> {
    (v.is_finite() && v > 0.0).then(|| v.round() as i64).filter(|n| *n > 0)
}

fn tanggal_json(v: &Value) -> Option<NaiveDate> {
    v.as_str().and_then(|s| s.get(..10)).and_then(|s| s.parse().ok())
}

/// `seri_sumber` of a published series: `{crawler: [{tanggal, nilai, sumber}], lapangan: [{tanggal, nilai, n}]}`.
/// Rows without a day or a positive price are dropped; both lists come back oldest first.
pub fn seri_dari_json(v: &Value) -> (Vec<TitikCrawler>, Vec<TitikLapangan>) {
    let baris = |kunci: &str| v[kunci].as_array().cloned().unwrap_or_default();
    let mut crawler: Vec<TitikCrawler> = baris("crawler")
        .iter()
        .filter_map(|t| {
            Some(TitikCrawler {
                tanggal: tanggal_json(&t["tanggal"])?,
                nilai: harga_valid(t["nilai"].as_f64()?)?,
                sumber: t["sumber"].as_str().unwrap_or("CRAWLER").to_string(),
            })
        })
        .collect();
    let mut lapangan: Vec<TitikLapangan> = baris("lapangan")
        .iter()
        .filter_map(|t| {
            Some(TitikLapangan {
                tanggal: tanggal_json(&t["tanggal"])?,
                nilai: harga_valid(t["nilai"].as_f64()?)?,
                n: t["n"].as_i64().filter(|n| *n > 0).unwrap_or(1),
            })
        })
        .collect();
    crawler.sort_by(|a, b| a.tanggal.cmp(&b.tanggal).then_with(|| a.sumber.cmp(&b.sumber)));
    lapangan.sort_by_key(|t| t.tanggal);
    (crawler, lapangan)
}

/// Observed prices from the database, as `(day, price, origin)` rows and `(day, price, entries)` rows.
pub fn seri_dari_baris(
    crawler: Vec<(NaiveDate, f64, String)>,
    lapangan: Vec<(NaiveDate, f64, i64)>,
) -> (Vec<TitikCrawler>, Vec<TitikLapangan>) {
    let mut c: Vec<TitikCrawler> = crawler
        .into_iter()
        .filter_map(|(tanggal, nilai, sumber)| {
            Some(TitikCrawler { tanggal, nilai: harga_valid(nilai)?, sumber })
        })
        .collect();
    let mut l: Vec<TitikLapangan> = lapangan
        .into_iter()
        .filter_map(|(tanggal, nilai, n)| {
            Some(TitikLapangan { tanggal, nilai: harga_valid(nilai)?, n: n.max(1) })
        })
        .collect();
    c.sort_by(|a, b| a.tanggal.cmp(&b.tanggal).then_with(|| a.sumber.cmp(&b.sumber)));
    l.sort_by_key(|t| t.tanggal);
    (c, l)
}

/// A projected price with its band, repaired so that `bawah <= nilai <= atas` and every bound is positive. `None`
/// when the price itself is not a positive number; the flag says whether the band had to be repaired.
pub fn rapikan_titik(
    nilai: f64,
    bawah: Option<f64>,
    atas: Option<f64>,
) -> Option<(f64, Option<f64>, Option<f64>, bool)> {
    if !(nilai.is_finite() && nilai > 0.0) {
        return None;
    }
    let positif = |v: Option<f64>| v.filter(|b| b.is_finite() && *b > 0.0);
    let (b, a) = (positif(bawah), positif(atas));
    let mut diperbaiki = b != bawah || a != atas;
    let (b, a) = match (b, a) {
        (Some(b), Some(a)) => {
            let (lo, hi) = if b <= a { (b, a) } else { (a, b) };
            let (lo, hi) = (lo.min(nilai), hi.max(nilai));
            diperbaiki |= lo != b || hi != a;
            (Some(lo), Some(hi))
        }
        // One bound alone is no band.
        (Some(_), None) | (None, Some(_)) => {
            diperbaiki = true;
            (None, None)
        }
        (None, None) => (None, None),
    };
    Some((nilai, b, a, diperbaiki))
}

/// Keep only projected points after the cutoff with a positive price, and repair their bands.
pub fn rapikan_jalur(jalur: &mut Vec<TitikProyeksi>, cutoff: Option<NaiveDate>) -> Vec<Peringatan> {
    let (mut dibuang, mut diperbaiki) = (0, 0);
    let mut hasil = Vec::with_capacity(jalur.len());
    for t in jalur.drain(..) {
        let setelah_cutoff = cutoff.is_none_or(|c| t.tanggal > c);
        match rapikan_titik(t.nilai, t.bawah, t.atas).filter(|_| setelah_cutoff) {
            Some((nilai, bawah, atas, perbaikan)) => {
                diperbaiki += usize::from(perbaikan);
                hasil.push(TitikProyeksi { nilai, bawah, atas, ..t });
            }
            None => dibuang += 1,
        }
    }
    hasil.sort_by_key(|t| t.horizon_hari);
    *jalur = hasil;
    let mut peringatan = Vec::new();
    if dibuang > 0 {
        peringatan.push(Peringatan::baru(
            NILAI_TIDAK_VALID,
            format!("{dibuang} titik proyeksi tidak ditampilkan karena nilainya tidak positif atau jatuh sebelum data terakhir."),
        ));
    }
    if diperbaiki > 0 {
        peringatan.push(Peringatan::baru(
            INTERVAL_DIPERBAIKI,
            format!(
                "Rentang {diperbaiki} titik proyeksi diperbaiki agar batas bawah ≤ proyeksi ≤ batas atas."
            ),
        ));
    }
    peringatan
}

/// Why the price is expected to move, one card per group of evidence.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KartuKendala {
    pub kelompok: String,
    pub judul: String,
    pub arah: String,
    pub kontribusi_pct: Option<f64>,
    pub kontribusi_rp: Option<f64>,
    pub skor: f64,
    pub sumber_bukti: Vec<String>,
    pub ringkasan: String,
    pub bukti: Value,
}

fn judul_kelompok(kelompok: &str) -> &'static str {
    match kelompok {
        "CUACA" => "Cuaca & iklim",
        "NERACA" => "Neraca pasokan",
        "LOGISTIK" => "Logistik & distribusi",
        "TETANGGA" => "Rambatan dari daerah tetangga",
        "LAPANGAN" => "Temuan tim lapangan",
        "TREN" => "Tren harga",
        "KALENDER" => "Kalender & hari besar",
        _ => "Faktor makro",
    }
}

fn bukti_kelompok(kelompok: &str) -> &'static [&'static str] {
    match kelompok {
        "CUACA" => &["BMKG"],
        "NERACA" => &["Surplus-Defisit"],
        "LOGISTIK" => &["Logistik"],
        "TETANGGA" => &["Tetangga"],
        "LAPANGAN" => &["Lapangan"],
        "TREN" => &["Riwayat harga"],
        "KALENDER" => &["Kalender"],
        _ => &["Makro"],
    }
}

/// Group of a factor named by an older model, from the words in its name.
pub fn kelompok_faktor(nama: &str) -> &'static str {
    let n = nama.to_lowercase();
    let ada = |kata: &[&str]| kata.iter().any(|k| n.contains(k));
    if ada(&["tren", "musiman", "momentum", "lag", "riwayat", "harga sebelum"]) {
        "TREN"
    } else if ada(&["hujan", "cuaca", "iklim", "suhu", "banjir", "kemarau", "angin"]) {
        "CUACA"
    } else if ada(&["pasokan", "neraca", "stok", "produksi", "panen", "surplus", "defisit"]) {
        "NERACA"
    } else if ada(&["logistik", "jalan", "angkut", "distribusi", "ongkos", "rute", "bbm", "penyeberangan"]) {
        "LOGISTIK"
    } else if ada(&["tetangga", "rambatan", "spasial", "antardaerah", "antarwilayah"]) {
        "TETANGGA"
    } else if ada(&["lapangan", "enumerator", "tim "]) {
        "LAPANGAN"
    } else if ada(&["libur", "hari raya", "ramadan", "lebaran", "natal", "tahun baru", "kalender", "musim"]) {
        "KALENDER"
    } else {
        "MAKRO"
    }
}

fn arah(kontribusi: Option<f64>) -> &'static str {
    match kontribusi {
        Some(k) if k > 0.0 => "NAIK",
        Some(k) if k < 0.0 => "TURUN",
        _ => "NETRAL",
    }
}

fn bulat(v: f64, digit: i32) -> f64 {
    let k = 10f64.powi(digit);
    (v * k).round() / k
}

fn urutkan_kartu(kartu: &mut [KartuKendala]) {
    let besar = |k: &KartuKendala| k.kontribusi_pct.map(f64::abs).unwrap_or(-1.0);
    kartu.sort_by(|a, b| besar(b).total_cmp(&besar(a)).then_with(|| b.skor.total_cmp(&a.skor)));
}

/// Cards written by the worker, checked one by one: unknown groups become `MAKRO`, a missing direction follows the
/// sign of the contribution, the score stays within 0..1 and the largest contribution comes first.
/// The calendar card is retold for `hari_ini`, because "besok" of the cycle is not "besok" of the reader.
pub fn kartu_dari_json(v: &Value, hari_ini: NaiveDate) -> Vec<KartuKendala> {
    let angka = |x: &Value| x.as_f64().filter(|f| f.is_finite());
    let mut kartu: Vec<KartuKendala> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter(|k| k.is_object())
        .map(|k| {
            let kelompok = k["kelompok"].as_str().map(|s| s.trim().to_ascii_uppercase()).unwrap_or_default();
            let kelompok = if KELOMPOK.contains(&kelompok.as_str()) { kelompok } else { "MAKRO".to_string() };
            let kontribusi_pct = angka(&k["kontribusi_pct"]);
            let arah = match k["arah"].as_str().map(|s| s.trim().to_ascii_uppercase()).as_deref() {
                Some(a @ ("NAIK" | "TURUN" | "NETRAL")) => a.to_string(),
                _ => arah(kontribusi_pct).to_string(),
            };
            let mut sumber_bukti: Vec<String> = k["sumber_bukti"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
                .take(MAKS_BUKTI)
                .collect();
            if sumber_bukti.is_empty() {
                sumber_bukti = bukti_kelompok(&kelompok).iter().map(|s| s.to_string()).collect();
            }
            let mut ringkasan = k["ringkasan"].as_str().unwrap_or_default().to_string();
            let mut bukti = if k["bukti"].is_object() { k["bukti"].clone() } else { json!({}) };
            if kelompok == "KALENDER"
                && let Some(terkini) = kernel::waktu::kartu_kalender(&ringkasan, &bukti, hari_ini)
            {
                (ringkasan, bukti) = terkini;
            }
            KartuKendala {
                judul: k["judul"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(judul_kelompok(&kelompok))
                    .to_string(),
                arah,
                kontribusi_pct: kontribusi_pct.map(|p| bulat(p, 2)),
                kontribusi_rp: angka(&k["kontribusi_rp"]).map(f64::round),
                skor: angka(&k["skor"]).map_or(0.0, |s| bulat(s.clamp(0.0, 1.0), 3)),
                sumber_bukti,
                ringkasan,
                bukti,
                kelompok,
            }
        })
        .collect();
    urutkan_kartu(&mut kartu);
    kartu
}

/// Cards from the factors of an older model, one per group: contributions are percentage points of the price, so
/// with a known price they are also rupiah. The score is the share of the total absolute contribution.
pub fn kartu_dari_faktor(faktor: &[Faktor], harga_dasar: Option<f64>) -> Vec<KartuKendala> {
    let mut per: BTreeMap<&'static str, Vec<&Faktor>> = BTreeMap::new();
    for f in faktor.iter().filter(|f| f.kontribusi.is_finite()) {
        per.entry(kelompok_faktor(&f.nama)).or_default().push(f);
    }
    let total: f64 = per.values().flatten().map(|f| f.kontribusi.abs()).sum();
    let mut kartu: Vec<KartuKendala> = per
        .into_iter()
        .map(|(kelompok, mut isi)| {
            isi.sort_by(|a, b| b.kontribusi.abs().total_cmp(&a.kontribusi.abs()));
            let pct: f64 = isi.iter().map(|f| f.kontribusi).sum();
            let ringkasan = isi
                .iter()
                .map(|f| {
                    let tanda = if f.kontribusi >= 0.0 { "+" } else { "" };
                    let angka = format!("{tanda}{:.1}", f.kontribusi).replace('.', ",");
                    if f.detail.is_empty() {
                        format!("{} ({angka} poin persen)", f.nama)
                    } else {
                        format!("{} ({angka} poin persen): {}", f.nama, f.detail)
                    }
                })
                .collect::<Vec<_>>()
                .join("; ");
            let judul = match isi.as_slice() {
                [satu] => satu.nama.clone(),
                _ => judul_kelompok(kelompok).to_string(),
            };
            KartuKendala {
                kelompok: kelompok.to_string(),
                judul,
                arah: arah(Some(pct)).to_string(),
                kontribusi_pct: Some(bulat(pct, 2)),
                kontribusi_rp: harga_dasar.filter(|h| *h > 0.0).map(|h| (h * pct / 100.0).round()),
                skor: if total > 0.0 { bulat(pct.abs() / total, 3) } else { 0.0 },
                sumber_bukti: bukti_kelompok(kelompok).iter().map(|s| s.to_string()).collect(),
                ringkasan,
                bukti: json!({
                    "asal": "faktor_model",
                    "faktor": isi.iter().map(|f| json!({ "nama": f.nama, "kontribusi_pct": f.kontribusi, "detail": f.detail })).collect::<Vec<_>>(),
                }),
            }
        })
        .collect();
    urutkan_kartu(&mut kartu);
    kartu
}

/// The `faktor` column of a projection: older models wrote `[{nama, kontribusi, detail}]`, the ML cycle writes its
/// evidence cards there. Both come back as factors for the existing narration and as cards.
pub fn baca_faktor(v: &Value, hari_ini: NaiveDate) -> (Vec<Faktor>, Vec<KartuKendala>) {
    let kartu_baru = v.as_array().is_some_and(|a| a.iter().any(|k| k.get("kelompok").is_some()));
    if !kartu_baru {
        return (serde_json::from_value(v.clone()).unwrap_or_default(), Vec::new());
    }
    let kartu = kartu_dari_json(v, hari_ini);
    let faktor = kartu
        .iter()
        .filter_map(|k| {
            Some(Faktor { nama: k.judul.clone(), kontribusi: k.kontribusi_pct?, detail: k.ringkasan.clone() })
        })
        .collect();
    (faktor, kartu)
}

/// What a fallback description of a model knows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RingkasModel {
    pub nama: String,
    pub family: Option<String>,
    pub versi: String,
    pub mape: Option<f64>,
    pub rmse: Option<f64>,
    pub horizon_hari: Option<i32>,
    pub dilatih_pada: Option<String>,
    pub cutoff_data: Option<NaiveDate>,
    /// Challengers as `(family, name, MAPE)`.
    pub kandidat: Vec<(String, String, Option<f64>)>,
    pub metode_seleksi: Option<String>,
}

const KUNCI_MODEL: [&str; 15] = [
    "nama",
    "family",
    "versi",
    "mape_pct",
    "mae_idr",
    "rmse_idr",
    "r2",
    "horizon_hari",
    "dilatih_pada",
    "cutoff_data",
    "jumlah_sampel_crawler",
    "jumlah_sampel_lapangan",
    "proporsi_sumber",
    "metode_seleksi",
    "sumber",
];

/// The winning model as the worker described it, with every documented key present; `None` for an empty object.
pub fn model_terpilih_dari_json(v: &Value, asal: Asal) -> Option<Value> {
    let isi = v.as_object().filter(|m| !m.is_empty())?;
    let mut m: Map<String, Value> = isi.clone();
    for kunci in KUNCI_MODEL {
        m.entry(kunci).or_insert(Value::Null);
    }
    if !m.get("bobot_ensemble").is_some_and(Value::is_object) {
        m.insert("bobot_ensemble".into(), json!({}));
    }
    if !m.get("kandidat").is_some_and(Value::is_array) {
        m.insert("kandidat".into(), json!([]));
    }
    m.insert("sumber".into(), json!(asal.kode()));
    Some(Value::Object(m))
}

/// The same shape built from what the registry or an older cycle knows; unknown scores stay `null`.
pub fn model_terpilih_bawaan(r: &RingkasModel, asal: Asal) -> Value {
    let bulat2 = |v: Option<f64>| v.filter(|f| f.is_finite()).map(|f| bulat(f, 2));
    let mut kandidat: Vec<Value> = vec![json!({
        "family": r.family, "nama": r.nama, "mape_pct": bulat2(r.mape), "mae_idr": null, "rmse_idr": bulat2(r.rmse),
        "r2": null, "n_fold": null, "menang": true,
    })];
    kandidat.extend(r.kandidat.iter().map(|(family, nama, mape)| {
        json!({
            "family": family, "nama": nama, "mape_pct": bulat2(*mape), "mae_idr": null, "rmse_idr": null, "r2": null,
            "n_fold": null, "menang": false,
        })
    }));
    json!({
        "nama": r.nama,
        "family": r.family,
        "versi": r.versi,
        "mape_pct": bulat2(r.mape),
        "mae_idr": null,
        "rmse_idr": bulat2(r.rmse),
        "r2": null,
        "horizon_hari": r.horizon_hari,
        "dilatih_pada": r.dilatih_pada,
        "cutoff_data": r.cutoff_data,
        "jumlah_sampel_crawler": null,
        "jumlah_sampel_lapangan": null,
        "bobot_ensemble": {},
        "proporsi_sumber": null,
        "kandidat": kandidat,
        "metode_seleksi": r.metode_seleksi,
        "sumber": asal.kode(),
    })
}

/// Everything shown beside a projection besides the projection itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KonteksProyeksi {
    /// Last day with a real observation; the first projected day comes after it.
    pub cutoff_data: Option<NaiveDate>,
    pub model_terpilih: Option<Value>,
    pub seri_crawler: Vec<TitikCrawler>,
    pub seri_lapangan: Vec<TitikLapangan>,
    pub kartu_kendala: Vec<KartuKendala>,
    pub peringatan: Vec<Peringatan>,
    pub kabupaten_tersedia: Vec<String>,
    /// Set by `lengkapi`.
    pub umur_data_hari: Option<i64>,
    /// Newest observation known: the cutoff or a newer observed price. Set by `lengkapi`.
    pub tanggal_data_terakhir: Option<NaiveDate>,
}

impl KonteksProyeksi {
    /// Derive age and notes for `hari_ini` (WIB). Cards come from the factors when the worker wrote none.
    pub fn lengkapi(&mut self, asal: Asal, hari_ini: NaiveDate, faktor: &[Faktor], harga_dasar: Option<f64>) {
        let cutoff = self.cutoff_data;
        let terakhir_diamati = self
            .seri_crawler
            .iter()
            .map(|t| t.tanggal)
            .chain(self.seri_lapangan.iter().map(|t| t.tanggal))
            .filter(|t| *t <= hari_ini)
            .max();
        self.tanggal_data_terakhir = cutoff.max(terakhir_diamati);
        self.umur_data_hari = umur_hari(cutoff, hari_ini);
        let mut peringatan = Vec::new();
        match (cutoff, self.umur_data_hari) {
            (Some(c), Some(umur)) if basi(Some(umur)) => peringatan.push(Peringatan::baru(
                DATA_BASI,
                format!(
                    "Data terakhir {} ({umur} hari lalu), lebih dari {AMBANG_BASI_HARI} hari. Proyeksi ini belum \
                     mencerminkan harga terkini; periksa crawler dan siklus ML sebelum dipakai untuk keputusan.",
                    tanggal_id(c)
                ),
            )),
            (None, _) => peringatan.push(Peringatan::baru(
                CUTOFF_TIDAK_DIKETAHUI,
                "Tanggal data terakhir proyeksi ini tidak tercatat; umurnya tidak dapat dinilai.",
            )),
            _ => {}
        }
        if let (Some(c), Some(baru)) = (cutoff, terakhir_diamati)
            && (baru - c).num_days() > AMBANG_BASI_HARI
        {
            peringatan.push(Peringatan::baru(
                MODEL_TERTINGGAL,
                format!(
                    "Sudah ada harga teramati hingga {}, tetapi proyeksi ini hanya memakai data hingga {}.",
                    tanggal_id(baru),
                    tanggal_id(c)
                ),
            ));
        }
        if asal == Asal::Demo {
            peringatan.push(Peringatan::baru(
                DATA_DEMO,
                "Proyeksi ini berasal dari data contoh (demo) karena belum ada model atau siklus ML untuk wilayah ini.",
            ));
        }
        peringatan.append(&mut self.peringatan);
        self.peringatan = rapikan_peringatan(peringatan);
        if self.kartu_kendala.is_empty() {
            self.kartu_kendala = kartu_dari_faktor(faktor, harga_dasar);
        }
    }

    pub fn data_basi(&self) -> bool {
        basi(self.umur_data_hari)
    }

    /// Fields of a table row: no observed series.
    pub fn json_ringkas(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("cutoff_data".into(), json!(self.cutoff_data));
        m.insert("tanggal_data_terakhir".into(), json!(self.tanggal_data_terakhir));
        m.insert("umur_data_hari".into(), json!(self.umur_data_hari));
        m.insert("data_basi".into(), json!(self.data_basi()));
        m.insert("model_terpilih".into(), self.model_terpilih.clone().unwrap_or(Value::Null));
        m.insert("kartu_kendala".into(), json!(self.kartu_kendala));
        m.insert("peringatan".into(), json!(self.peringatan));
        m.insert("kabupaten_tersedia".into(), json!(self.kabupaten_tersedia));
        m
    }

    /// Fields of a detail view, with the observed series.
    pub fn json_lengkap(&self) -> Map<String, Value> {
        let mut m = self.json_ringkas();
        m.insert("seri_crawler".into(), json!(self.seri_crawler));
        m.insert("seri_lapangan".into(), json!(self.seri_lapangan));
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    fn hari(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, d).unwrap()
    }

    #[test]
    fn newest_data_wins_and_seed_data_only_when_alone() {
        let demo_baru = (Asal::Demo, Some(hari(12, 21)));
        let model_lama = (Asal::Model, Some(hari(11, 9)));
        let siklus_baru = (Asal::SiklusMl, Some(hari(12, 21)));
        assert_eq!(pilih_terbaru(&[model_lama, siklus_baru]), Some(1));
        assert_eq!(pilih_terbaru(&[siklus_baru, model_lama]), Some(0));
        // Seed data loses even when it looks newer.
        assert_eq!(pilih_terbaru(&[demo_baru, model_lama]), Some(1));
        assert_eq!(pilih_terbaru(&[demo_baru]), Some(0));
        // A tie goes to the promoted model; an unknown day loses to a known one.
        assert_eq!(pilih_terbaru(&[siklus_baru, (Asal::Model, Some(hari(12, 21)))]), Some(1));
        assert_eq!(pilih_terbaru(&[(Asal::SiklusMl, None), model_lama]), Some(1));
        assert_eq!(pilih_terbaru(&[(Asal::SiklusMl, None), demo_baru]), Some(0));
        assert_eq!(pilih_terbaru(&[]), None);
        assert_eq!(Asal::dari_sumber(" demo "), Asal::Demo);
        assert_eq!(Asal::dari_sumber("SIKLUS_ML").kode(), "SIKLUS_ML");
        assert_eq!(Asal::dari_sumber("MODEL"), Asal::Model);
    }

    #[test]
    fn data_older_than_a_week_is_stale_and_says_so() {
        let hari_ini = hari(12, 22);
        assert_eq!(umur_hari(Some(hari(11, 9)), hari_ini), Some(43));
        assert_eq!(umur_hari(Some(hari(12, 30)), hari_ini), Some(0));
        assert!(!basi(Some(7)) && basi(Some(8)) && !basi(None));

        let mut k = KonteksProyeksi { cutoff_data: Some(hari(11, 9)), ..Default::default() };
        k.lengkapi(Asal::Demo, hari_ini, &[], None);
        assert!(k.data_basi());
        let kode: Vec<&str> = k.peringatan.iter().map(|p| p.kode.as_str()).collect();
        assert_eq!(kode, [DATA_BASI, DATA_DEMO]);
        assert!(k.peringatan[0].pesan.contains("9 Nov 2026 (43 hari lalu)"), "{:?}", k.peringatan);

        let mut segar = KonteksProyeksi {
            cutoff_data: Some(hari(12, 21)),
            peringatan: vec![Peringatan::baru("SERI_PENDEK", "seri pendek")],
            ..Default::default()
        };
        segar.lengkapi(Asal::SiklusMl, hari_ini, &[], None);
        assert_eq!((segar.umur_data_hari, segar.data_basi()), (Some(1), false));
        assert_eq!(segar.peringatan, [Peringatan::baru("SERI_PENDEK", "seri pendek")]);
        let json = segar.json_lengkap();
        assert_eq!((&json["cutoff_data"], &json["data_basi"]), (&json!("2026-12-21"), &json!(false)));

        let mut tanpa = KonteksProyeksi::default();
        tanpa.lengkapi(Asal::Model, hari_ini, &[], None);
        assert_eq!(tanpa.peringatan[0].kode, CUTOFF_TIDAK_DIKETAHUI);
        assert!(!tanpa.data_basi());
    }

    #[test]
    fn newer_observations_than_the_cutoff_are_named() {
        let mut k = KonteksProyeksi {
            cutoff_data: Some(hari(11, 9)),
            seri_crawler: vec![TitikCrawler {
                tanggal: hari(12, 21),
                nilai: 60_000,
                sumber: "SRC-BI".into(),
            }],
            seri_lapangan: vec![TitikLapangan { tanggal: hari(11, 8), nilai: 59_000, n: 3 }],
            ..Default::default()
        };
        k.lengkapi(Asal::Model, hari(12, 22), &[], None);
        assert_eq!(k.tanggal_data_terakhir, Some(hari(12, 21)));
        assert!(k.peringatan.iter().any(|p| p.kode == MODEL_TERTINGGAL && p.pesan.contains("21 Des 2026")));
        assert_eq!(k.peringatan[0].kode, DATA_BASI);
    }

    #[test]
    fn projected_points_start_after_the_cutoff_and_keep_a_valid_band() {
        let titik = |h: i32, d: u32, nilai: f64, bawah: Option<f64>, atas: Option<f64>| TitikProyeksi {
            horizon_hari: h,
            tanggal: hari(12, d),
            nilai,
            bawah,
            atas,
        };
        let mut jalur = vec![
            titik(3, 24, 61_000.0, Some(63_000.0), Some(59_000.0)), // reversed band
            titik(0, 21, 60_000.0, None, None),                     // the cutoff day itself
            titik(1, 22, 60_500.0, Some(59_000.0), Some(62_000.0)),
            titik(2, 23, -5.0, Some(1.0), Some(2.0)), // not a price
            titik(4, 25, 61_500.0, Some(-1.0), Some(63_000.0)), // a bound that is not a price
            titik(5, 26, 64_000.0, Some(60_000.0), Some(63_000.0)), // value above its band
        ];
        let peringatan = rapikan_jalur(&mut jalur, Some(hari(12, 21)));
        assert_eq!(jalur.iter().map(|t| t.horizon_hari).collect::<Vec<_>>(), [1, 3, 4, 5]);
        assert_eq!(jalur[0].tanggal, hari(12, 22));
        for t in &jalur {
            assert!(t.nilai > 0.0);
            if let (Some(b), Some(a)) = (t.bawah, t.atas) {
                assert!(b > 0.0 && b <= t.nilai && t.nilai <= a, "{t:?}");
            }
        }
        assert_eq!((jalur[1].bawah, jalur[1].atas), (Some(59_000.0), Some(63_000.0)));
        assert_eq!((jalur[2].bawah, jalur[2].atas), (None, None));
        assert_eq!((jalur[3].bawah, jalur[3].atas), (Some(60_000.0), Some(64_000.0)));
        let kode: Vec<&str> = peringatan.iter().map(|p| p.kode.as_str()).collect();
        assert_eq!(kode, [NILAI_TIDAK_VALID, INTERVAL_DIPERBAIKI]);
        assert!(peringatan[0].pesan.starts_with("2 titik"));

        let mut bersih = vec![titik(1, 22, 60_500.0, Some(59_000.0), Some(62_000.0))];
        assert!(rapikan_jalur(&mut bersih, Some(hari(12, 21))).is_empty());
        assert_eq!(rapikan_titik(f64::NAN, None, None), None);
    }

    #[test]
    fn worker_cards_are_checked_and_ordered() {
        let kartu = kartu_dari_json(&json!([
            { "kelompok": "tren", "judul": "Tren", "arah": "NAIK", "kontribusi_pct": 0.5, "skor": 0.2,
              "sumber_bukti": ["PIHPS"], "ringkasan": "naik pelan", "bukti": { "kemiringan": 0.1 } },
            { "kelompok": "CUACA", "judul": "", "kontribusi_pct": -2.4, "kontribusi_rp": -1440.4, "skor": 3,
              "ringkasan": "hujan reda", "bukti": "bukan objek" },
            { "kelompok": "ASING", "arah": "ke samping" },
            "bukan kartu",
        ]), hari(12, 24));
        assert_eq!(kartu.len(), 3);
        let cuaca = &kartu[0];
        assert_eq!(
            (cuaca.kelompok.as_str(), cuaca.arah.as_str(), cuaca.judul.as_str()),
            ("CUACA", "TURUN", "Cuaca & iklim")
        );
        assert_eq!(
            (cuaca.skor, cuaca.kontribusi_rp, &cuaca.sumber_bukti),
            (1.0, Some(-1440.0), &vec!["BMKG".to_string()])
        );
        assert_eq!(cuaca.bukti, json!({}));
        assert_eq!(
            (kartu[1].kelompok.as_str(), &kartu[1].sumber_bukti),
            ("TREN", &vec!["PIHPS".to_string()])
        );
        assert_eq!((kartu[2].kelompok.as_str(), kartu[2].arah.as_str()), ("MAKRO", "NETRAL"));
        assert!(kartu_dari_json(&json!({}), hari(12, 24)).is_empty());
    }

    #[test]
    fn older_factors_become_one_card_per_group() {
        let f = |nama: &str, kontribusi: f64| Faktor { nama: nama.into(), kontribusi, detail: String::new() };
        let kartu = kartu_dari_faktor(
            &[
                f("Curah hujan sentra", 3.0),
                f("Tren harga", -1.0),
                f("Hari raya", 0.5),
                f("Banjir jalur", 1.0),
            ],
            Some(50_000.0),
        );
        assert_eq!(
            kartu.iter().map(|k| k.kelompok.as_str()).collect::<Vec<_>>(),
            ["CUACA", "TREN", "KALENDER"]
        );
        let cuaca = &kartu[0];
        assert_eq!(
            (cuaca.arah.as_str(), cuaca.kontribusi_pct, cuaca.kontribusi_rp),
            ("NAIK", Some(4.0), Some(2000.0))
        );
        assert_eq!((cuaca.judul.as_str(), cuaca.skor), ("Cuaca & iklim", 0.727));
        assert!(cuaca.ringkasan.starts_with("Curah hujan sentra (+3,0 poin persen)"), "{}", cuaca.ringkasan);
        assert_eq!((kartu[1].arah.as_str(), kartu[1].judul.as_str()), ("TURUN", "Tren harga"));
        assert_eq!(kelompok_faktor("Pola musiman"), "TREN");
        assert_eq!(kelompok_faktor("Musim tanam"), "KALENDER");
        assert_eq!(kelompok_faktor("Ongkos angkut"), "LOGISTIK");
        assert!(kartu_dari_faktor(&[], None).is_empty());
    }

    #[test]
    fn worker_series_and_models_are_read_leniently() {
        let (crawler, lapangan) = seri_dari_json(&json!({
            "crawler": [
                { "tanggal": "2026-12-21", "nilai": 61000.4, "sumber": "PIHPS" },
                { "tanggal": "2026-12-20", "nilai": 60000, "sumber": "SRC-BI" },
                { "tanggal": "2026-12-19", "nilai": 0, "sumber": "PIHPS" },
                { "tanggal": "rusak", "nilai": 1 },
            ],
            "lapangan": [{ "tanggal": "2026-12-18T00:00:00Z", "nilai": 59500, "n": 4 }, { "tanggal": "2026-12-17", "nilai": 59000 }],
        }));
        assert_eq!(crawler.iter().map(|t| t.nilai).collect::<Vec<_>>(), [60_000, 61_000]);
        assert_eq!(lapangan.iter().map(|t| (t.tanggal.day(), t.n)).collect::<Vec<_>>(), [(17, 1), (18, 4)]);
        assert_eq!(seri_dari_json(&json!({})), (vec![], vec![]));

        let (c, l) = seri_dari_baris(
            vec![(hari(12, 2), 10.0, "SRC-BI".into()), (hari(12, 1), -1.0, "SRC-BI".into())],
            vec![(hari(12, 1), 9.6, 0)],
        );
        assert_eq!((c.len(), l[0].nilai, l[0].n), (1, 10, 1));

        assert_eq!(model_terpilih_dari_json(&json!({}), Asal::SiklusMl), None);
        let m =
            model_terpilih_dari_json(&json!({ "nama": "Holt", "mape_pct": 3.1 }), Asal::SiklusMl).unwrap();
        assert_eq!(
            (&m["sumber"], &m["kandidat"], &m["bobot_ensemble"], &m["r2"]),
            (&json!("SIKLUS_ML"), &json!([]), &json!({}), &Value::Null)
        );

        let bawaan = model_terpilih_bawaan(
            &RingkasModel {
                nama: "Holt".into(),
                family: Some("holt".into()),
                versi: "v1".into(),
                mape: Some(3.456),
                kandidat: vec![("naive".into(), "Baseline naif".into(), Some(4.0))],
                ..Default::default()
            },
            Asal::Model,
        );
        assert_eq!((&bawaan["mape_pct"], &bawaan["sumber"]), (&json!(3.46), &json!("MODEL")));
        assert_eq!(bawaan["kandidat"].as_array().map(Vec::len), Some(2));
        assert_eq!(
            (&bawaan["kandidat"][0]["menang"], &bawaan["kandidat"][1]["mape_pct"]),
            (&json!(true), &json!(4.0))
        );
    }

    #[test]
    fn the_factor_column_holds_either_factors_or_cards() {
        let (faktor, kartu) =
            baca_faktor(&json!([{ "nama": "Tren harga", "kontribusi": 2.0, "detail": "naik" }]), hari(12, 24));
        assert_eq!((faktor.len(), kartu.len()), (1, 0));
        let (faktor, kartu) = baca_faktor(&json!([
            { "kelompok": "CUACA", "judul": "Hujan lebat", "kontribusi_pct": 1.5, "ringkasan": "BMKG: hujan lebat" },
            { "kelompok": "TREN", "judul": "Tren", "kontribusi_pct": null },
        ]), hari(12, 24));
        assert_eq!(kartu.len(), 2);
        assert_eq!(
            faktor,
            [Faktor { nama: "Hujan lebat".into(), kontribusi: 1.5, detail: "BMKG: hujan lebat".into() }]
        );
        assert_eq!(baca_faktor(&json!("rusak"), hari(12, 24)), (vec![], vec![]));
    }

    #[test]
    fn notes_are_unique_with_stale_data_first() {
        let p = rapikan_peringatan(vec![
            Peringatan::baru("SERI_PENDEK", "a"),
            Peringatan::baru(DATA_BASI, "b"),
            Peringatan::baru("SERI_PENDEK", "c"),
        ]);
        assert_eq!(p.iter().map(|p| p.kode.as_str()).collect::<Vec<_>>(), [DATA_BASI, "SERI_PENDEK"]);
        assert_eq!(p[1].pesan, "a");
        let dari_json = peringatan_dari_json(
            &json!([{ "kode": "X" }, { "pesan": "tanpa kode" }, { "kode": "Y", "pesan": "y" }]),
        );
        assert_eq!(dari_json, [Peringatan::baru("X", "X"), Peringatan::baru("Y", "y")]);
        assert_eq!(tanggal_id(hari(12, 1)), "1 Des 2026");
    }
}
