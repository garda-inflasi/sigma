//! Spillover of food-price inflation between the regencies of Aceh and the equalisation plan that answers it.
//!
//! 1. Price pressure per regency and commodity: the ML forecast at 30 days when fresh, else the actual 30-day price
//!    change, else the price change implied by the supply balance (`neraca_wilayah.delta_harga_pct`).
//! 2. Spatial structure: graph weights from the neighbour graph ([`crate::graf`]), global and local Moran's I and a
//!    category per regency ([`crate::moran`]).
//! 3. Plan: every deficit is served by the surplus that reaches it fastest (minimum-cost flow on travel time,
//!    capacity = surplus), then the nearest cold-storage stock, then market operations; transport subsidies and
//!    mitigation where links are long, cross the sea or are disrupted.
//! 4. Impact: price drop = `delta_harga_pct × min(1, covered / deficit) × efektivitas`, rolled up with ASSUMED CPI
//!    weights per commodity and population weights per regency to the province and the nation.
//!
//! Every estimate carries its method and assumptions; nothing here is an official statistic.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Duration, NaiveDate, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};

use crate::Koordinat;
use crate::graf::{FAKTOR_TUTUP_TOTAL, Graf, Lintasan, Moda, TepiWilayah, faktor_gangguan};
use crate::moran::{KategoriSpasial, interpretasi, kategori, moran_global, moran_lokal};
use crate::optimasi::{Batas, Jalur, TARIF_BAWAAN_TON_KM, optimalkan_waktu, pisah_posisi};

/// ASSUMED share of each commodity in the whole consumer basket (fraction of 1). These are planning values, NOT
/// official BPS weights: there are no CPI weights per regency or commodity in the database yet. Replace them with
/// the weights of the BPS cost-of-living survey (SBH) as soon as those are loaded.
pub const BOBOT_IHK_KOMODITAS_ASUMSI: &[(&str, f64)] = &[
    ("BRS-MED", 0.032),
    ("BRS-PRM", 0.008),
    ("DAG-AYM", 0.011),
    ("TLR", 0.007),
    ("MYK", 0.0055),
    ("MYK-KMS", 0.0055),
    ("GLA", 0.0045),
    ("IKN-TGK", 0.0045),
    ("BWM", 0.004),
    ("CBM-KRT", 0.0035),
    ("DAG-SPI", 0.0035),
    ("CBR-RWT", 0.0025),
    ("BWP", 0.002),
    ("TMT", 0.0015),
    ("KTG", 0.001),
];
/// Assumed weight of a commodity missing from [`BOBOT_IHK_KOMODITAS_ASUMSI`].
pub const BOBOT_IHK_LAINNYA_ASUMSI: f64 = 0.001;
/// Share of the balance-driven price rise that the covered volume removes (assumption).
pub const EFEKTIVITAS_BAWAAN: f64 = 0.8;
/// Price pressure (percent) that calls for a package even without a deficit.
pub const AMBANG_TEKANAN_PCT: f64 = 1.0;
/// Oldest ML forecast base (days before the reference day) still used as pressure.
pub const MAKS_UMUR_PROYEKSI_HARI: i64 = 14;
/// Oldest last price day (days before the reference day) still used as pressure.
pub const MAKS_UMUR_HARGA_HARI: i64 = 14;
/// Routes longer than this (hours) get a transport subsidy.
pub const JAM_SUBSIDI_ONGKOS: f64 = 8.0;
/// Routes dearer than this per tonne get a transport subsidy.
pub const BIAYA_PER_TON_SUBSIDI: f64 = 1_000_000.0;
/// Share of the freight cost covered by the transport subsidy (assumption).
pub const PORSI_SUBSIDI_ONGKOS: f64 = 0.5;
pub const MAKS_PENYESUAIAN: usize = 50;
/// Balances within half a tonne count as balanced.
const AMBANG_SEIMBANG_TON: f64 = 0.5;
/// Volumes below this are noise (same as the optimiser).
const TON_DERAU: f64 = 0.05;
/// A balance-driven price change is never scaled beyond this (percent).
const BATAS_DELTA_PCT: f64 = 50.0;

/// Assumed CPI weight of a commodity (fraction of the whole basket).
pub fn bobot_ihk(komoditas_kode: &str) -> f64 {
    BOBOT_IHK_KOMODITAS_ASUMSI
        .iter()
        .find(|(k, _)| *k == komoditas_kode)
        .map_or(BOBOT_IHK_LAINNYA_ASUMSI, |(_, w)| *w)
}

// ── Input ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub struct InflasiResmi {
    pub periode: NaiveDate,
    pub mtm: f64,
    pub yoy: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WilayahDasar {
    pub kode: String,
    pub nama: String,
    pub titik: Koordinat,
    pub penduduk: Option<f64>,
    /// Official (non-demo) BPS inflation of this regency, when published.
    pub inflasi_resmi: Option<InflasiResmi>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KomoditasDasar {
    pub kode: String,
    pub nama: String,
    /// Reference price per kg or litre (Rp); 0 when unknown.
    pub harga_acuan: f64,
}

/// Supply balance of one commodity in one regency. Positive tonnes are surplus.
#[derive(Debug, Clone, PartialEq)]
pub struct NeracaKab {
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub ton: f64,
    /// Price change implied by the balance (percent, positive = pressure).
    pub delta_harga_pct: f64,
}

/// Price change over about 30 days, from an ML forecast or from observed prices.
#[derive(Debug, Clone, PartialEq)]
pub struct PerubahanHarga {
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub perubahan_pct: f64,
    /// Forecast base day, or the last observed price day.
    pub tanggal: NaiveDate,
}

/// One explanatory card of the ML cycle (`ml_forecast_series.kartu_kendala`) that pushes prices up.
#[derive(Debug, Clone, PartialEq)]
pub struct KartuPenyebab {
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub kelompok: String,
    pub ringkasan: String,
    pub skor: f64,
    pub kontribusi_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GangguanWilayah {
    pub kabupaten_kode: String,
    /// `TUTUP_TOTAL` or `TERHAMBAT`.
    pub tingkat: String,
    pub judul: String,
}

/// Stock of one commodity in one operating cold storage.
#[derive(Debug, Clone, PartialEq)]
pub struct StokCs {
    pub kode: String,
    pub nama: String,
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub ton: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InputPemerataan {
    /// Period of the supply balance.
    pub periode: NaiveDate,
    /// Reference day of the price windows (today, or the end of the requested period).
    pub acuan: NaiveDate,
    pub dibuat_pada: DateTime<Utc>,
    pub wilayah: Vec<WilayahDasar>,
    pub penduduk_provinsi: Option<f64>,
    pub penduduk_nasional: Option<f64>,
    pub tepi: Vec<TepiWilayah>,
    pub gangguan: Vec<GangguanWilayah>,
    pub komoditas: Vec<KomoditasDasar>,
    pub neraca: Vec<NeracaKab>,
    /// `sumber` values of the balance rows (e.g. `DEMO`).
    pub sumber_neraca: Vec<String>,
    pub proyeksi: Vec<PerubahanHarga>,
    pub harga_aktual: Vec<PerubahanHarga>,
    pub kartu: Vec<KartuPenyebab>,
    pub stok_cs: Vec<StokCs>,
}

/// Scenario change of a balance: tonnes added (positive) or removed (negative).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PenyesuaianNeraca {
    pub kabupaten_kode: String,
    pub komoditas_kode: Option<String>,
    pub ton: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub komoditas: Option<String>,
    pub efektivitas: f64,
    /// 0 means no limit.
    pub maks_jam: f64,
    pub tarif_ton_km: f64,
    pub penyesuaian: Vec<PenyesuaianNeraca>,
    /// Regencies treated as fully closed by road in a simulation.
    pub gangguan_tambahan: Vec<String>,
}

impl Default for Parameter {
    fn default() -> Self {
        Self {
            komoditas: None,
            efektivitas: EFEKTIVITAS_BAWAAN,
            maks_jam: 0.0,
            tarif_ton_km: TARIF_BAWAAN_TON_KM,
            penyesuaian: Vec::new(),
            gangguan_tambahan: Vec::new(),
        }
    }
}

// ── Output (HTTP contract of `/v1/spasial/pemerataan-inflasi`) ─────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusNeraca {
    Surplus,
    Seimbang,
    Defisit,
}

impl StatusNeraca {
    pub fn dari_ton(ton: f64) -> Self {
        if ton > AMBANG_SEIMBANG_TON {
            Self::Surplus
        } else if ton < -AMBANG_SEIMBANG_TON {
            Self::Defisit
        } else {
            Self::Seimbang
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SumberTekanan {
    ProyeksiMl,
    HargaAktual,
    Neraca,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MetodeInflasi {
    BpsResmi,
    ProksiHargaPangan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JenisLangkah {
    Redistribusi,
    ColdStorage,
    OperasiPasar,
    SubsidiOngkos,
    Mitigasi,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metode {
    pub tekanan: String,
    pub bobot_wilayah: String,
    pub bobot_komoditas: String,
    pub elastisitas: String,
    pub rambatan: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoranRingkas {
    pub nilai: f64,
    pub z: f64,
    pub p_kira: f64,
    pub interpretasi: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Penyebab {
    pub kelompok: String,
    pub ringkasan: String,
    pub bobot: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TetanggaHasil {
    pub kode: String,
    pub nama: String,
    pub jenis: Moda,
    pub jam_tempuh: f64,
    pub bobot: f64,
    pub status_neraca: StatusNeraca,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TekananKomoditas {
    pub komoditas_kode: String,
    pub tekanan_pct: f64,
    pub sumber: SumberTekanan,
    pub surplus_defisit_ton: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WilayahHasil {
    pub kode: String,
    pub nama: String,
    pub lat: f64,
    pub lng: f64,
    pub tekanan_pct: f64,
    pub inflasi_mtm_pct: f64,
    pub inflasi_yoy_pct: Option<f64>,
    pub metode_inflasi: MetodeInflasi,
    pub z: f64,
    pub lag_z: f64,
    pub moran_i_lokal: f64,
    pub kategori: KategoriSpasial,
    pub skor_rambatan: f64,
    pub skor_risiko: u8,
    pub status_neraca: StatusNeraca,
    pub surplus_defisit_ton: f64,
    pub komoditas_pemicu: Vec<String>,
    pub penyebab: Vec<Penyebab>,
    pub tetangga: Vec<TetanggaHasil>,
    pub penduduk: Option<f64>,
    /// Share of the province population used to roll regency figures up to the province.
    pub porsi_penduduk: f64,
    pub rincian_tekanan: Vec<TekananKomoditas>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Aliran {
    pub asal_kode: String,
    pub asal_nama: String,
    pub tujuan_kode: String,
    pub tujuan_nama: String,
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub volume_ton: f64,
    pub jarak_km: f64,
    pub jam_tempuh: f64,
    pub biaya_rp: i64,
    pub moda: Moda,
    pub jalur: Vec<String>,
    /// `[lng, lat]` points: regency centres and, on sea legs, the ports.
    pub koordinat: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Langkah {
    pub jenis: JenisLangkah,
    pub judul: String,
    pub rincian: String,
    pub volume_ton: Option<f64>,
    pub asal_kode: Option<String>,
    pub jam_tempuh: Option<f64>,
    pub biaya_rp: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Estimasi {
    pub penurunan_harga_pct: f64,
    pub penurunan_inflasi_kab_pp: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paket {
    pub kabupaten_kode: String,
    pub kabupaten_nama: String,
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub prioritas: u32,
    /// Price pressure of this commodity in this regency (forecast, observed, or balance-implied).
    pub tekanan_pct: f64,
    /// Price rise implied by the deficit (`delta_harga_pct`), which the plan's impact is measured against.
    pub tekanan_neraca_pct: f64,
    pub status_neraca: StatusNeraca,
    pub defisit_ton: f64,
    pub penyebab_utama: String,
    pub langkah: Vec<Langkah>,
    pub estimasi: Estimasi,
}

impl Paket {
    pub fn total_biaya_rp(&self) -> i64 {
        self.langkah.iter().filter_map(|l| l.biaya_rp).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DampakKab {
    pub kode: String,
    pub penurunan_inflasi_pp: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dampak {
    pub per_kabupaten: Vec<DampakKab>,
    pub provinsi_pp: f64,
    pub nasional_bps: f64,
    pub catatan: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ringkasan {
    pub total_volume_ton: f64,
    pub total_biaya_rp: i64,
    pub volume_cold_storage_ton: f64,
    pub belum_terpenuhi_ton: f64,
}

/// Inputs actually used by a simulation, echoed back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skenario {
    pub komoditas_kode: Option<String>,
    pub efektivitas: f64,
    pub maks_jam_tempuh: f64,
    pub penyesuaian: Vec<PenyesuaianNeraca>,
    pub gangguan_tambahan: Vec<String>,
}

impl From<&Parameter> for Skenario {
    fn from(p: &Parameter) -> Self {
        Self {
            komoditas_kode: p.komoditas.clone(),
            efektivitas: p.efektivitas,
            maks_jam_tempuh: p.maks_jam,
            penyesuaian: p.penyesuaian.clone(),
            gangguan_tambahan: p.gangguan_tambahan.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HasilPemerataan {
    pub periode: NaiveDate,
    pub dibuat_pada: DateTime<Utc>,
    pub cakupan_komoditas: Vec<String>,
    /// False when no supply balance is loaded: every `status_neraca` is then unknown, not balanced.
    pub neraca_tersedia: bool,
    pub metode: Metode,
    pub asumsi: Vec<String>,
    pub moran_global: MoranRingkas,
    pub wilayah: Vec<WilayahHasil>,
    pub aliran: Vec<Aliran>,
    pub paket: Vec<Paket>,
    pub dampak: Dampak,
    pub ringkasan: Ringkasan,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skenario: Option<Skenario>,
}

// ── Analysis ─────────────────────────────────────────────────────────────────

fn salah(pesan: impl Into<String>) -> KernelError {
    KernelError::Validation(pesan.into())
}

fn bulat(v: f64, desimal: i32) -> f64 {
    let f = 10f64.powi(desimal);
    let r = (v * f).round() / f;
    if r == 0.0 { 0.0 } else { r }
}

/// `1234567` → `1.234.567`.
fn ribuan(v: i64) -> String {
    let digit = v.unsigned_abs().to_string();
    let mut hasil = String::with_capacity(digit.len() + digit.len() / 3 + 1);
    for (i, c) in digit.chars().enumerate() {
        if i > 0 && (digit.len() - i).is_multiple_of(3) {
            hasil.push('.');
        }
        hasil.push(c);
    }
    if v < 0 { format!("-{hasil}") } else { hasil }
}

/// Decimal comma: `12.5` → `12,5`.
fn desimal(v: f64, d: usize) -> String {
    format!("{v:.d$}").replace('.', ",")
}

fn teks_moda(m: Moda) -> &'static str {
    match m {
        Moda::Darat => "jalan darat",
        Moda::Laut => "kapal penyeberangan",
        Moda::Campuran => "darat dan kapal penyeberangan",
    }
}

/// Neraca cell after scenario changes.
#[derive(Debug, Clone, Copy)]
struct Sel {
    ton: f64,
    delta: f64,
}

#[derive(Debug, Clone, Copy)]
struct TekananSel {
    pct: f64,
    sumber: SumberTekanan,
}

#[derive(Debug, Clone)]
struct Lepas {
    kab: usize,
    asal_kab: usize,
    cs_nama: String,
    ton: f64,
    jam: f64,
    biaya: i64,
}

/// Median of positive `−delta / ton` ratios: the price change per tonne of deficit of one commodity.
fn rasio_median(sel: &[(f64, f64)]) -> Option<f64> {
    let mut r: Vec<f64> = sel
        .iter()
        .filter(|(ton, _)| ton.abs() >= AMBANG_SEIMBANG_TON)
        .map(|(ton, delta)| -delta / ton)
        .filter(|r| r.is_finite() && *r > 0.0)
        .collect();
    if r.is_empty() {
        return None;
    }
    r.sort_by(f64::total_cmp);
    let m = r.len() / 2;
    Some(if r.len().is_multiple_of(2) {
        (r[m - 1] + r[m]) / 2.0
    } else {
        r[m]
    })
}

/// Full analysis: spillover, plan, and impact. `Validation` for a bad scenario, `NotFound` for a commodity
/// without a balance.
pub fn analisis(input: &InputPemerataan, p: &Parameter) -> Result<HasilPemerataan, KernelError> {
    if !(0.0..=1.0).contains(&p.efektivitas) {
        return Err(salah("efektivitas harus di antara 0 dan 1"));
    }
    if !(0.0..=240.0).contains(&p.maks_jam) {
        return Err(salah("maks_jam_tempuh harus di antara 0 dan 240"));
    }
    if !(p.tarif_ton_km.is_finite() && (0.0..=1_000_000.0).contains(&p.tarif_ton_km)) {
        return Err(salah("tarif per ton-km tidak valid"));
    }
    if p.penyesuaian.len() > MAKS_PENYESUAIAN {
        return Err(salah(format!(
            "penyesuaian paling banyak {MAKS_PENYESUAIAN} baris"
        )));
    }

    let n = input.wilayah.len();
    let kode: Vec<String> = input.wilayah.iter().map(|w| w.kode.clone()).collect();
    let indeks: HashMap<&str, usize> = kode.iter().enumerate().map(|(i, k)| (k.as_str(), i)).collect();
    let nama_kab = |i: usize| input.wilayah.get(i).map_or_else(String::new, |w| w.nama.clone());
    let komoditas: HashMap<&str, &KomoditasDasar> =
        input.komoditas.iter().map(|k| (k.kode.as_str(), k)).collect();
    let nama_kom = |k: &str| komoditas.get(k).map_or_else(|| k.to_string(), |x| x.nama.clone());

    // Commodity scope: those with a balance in the period. With no balance at all (a fresh environment), the
    // commodities with a fresh ML projection or observed price change still give pressure, spillover and impact;
    // there is then no surplus to move, so the plan stays empty.
    let ada_neraca: BTreeSet<&str> = input.neraca.iter().map(|x| x.komoditas_kode.as_str()).collect();
    let tanpa_neraca = ada_neraca.is_empty();
    let lingkup: BTreeSet<&str> = if tanpa_neraca {
        let terkini = |x: &&PerubahanHarga, umur: i64| {
            x.perubahan_pct.is_finite()
                && x.tanggal <= input.acuan
                && x.tanggal >= input.acuan - Duration::days(umur)
        };
        input
            .proyeksi
            .iter()
            .filter(|x| terkini(x, MAKS_UMUR_PROYEKSI_HARI))
            .chain(
                input
                    .harga_aktual
                    .iter()
                    .filter(|x| terkini(x, MAKS_UMUR_HARGA_HARI)),
            )
            .map(|x| x.komoditas_kode.as_str())
            .collect()
    } else {
        ada_neraca
    };
    let cakupan: Vec<String> = match &p.komoditas {
        Some(k) if lingkup.contains(k.as_str()) => vec![k.clone()],
        Some(_) => {
            return Err(KernelError::NotFound(
                "belum ada neraca wilayah maupun proyeksi/harga terkini untuk komoditas ini pada periode tersebut"
                    .into(),
            ));
        }
        None => lingkup.iter().map(|s| (*s).to_string()).collect(),
    };
    if tanpa_neraca && !p.penyesuaian.is_empty() {
        return Err(salah(
            "penyesuaian tonase memerlukan neraca wilayah; belum ada neraca pada periode ini",
        ));
    }
    let dalam_cakupan = |k: &str| cakupan.iter().any(|c| c == k);
    let bobot_total: f64 = cakupan.iter().map(|c| bobot_ihk(c)).sum();
    let bobot_relatif = |c: &str| {
        if bobot_total > 0.0 {
            bobot_ihk(c) / bobot_total
        } else {
            0.0
        }
    };

    // Balances, then the scenario changes; the balance-driven price change scales with the new tonnes.
    let mut sel: Vec<BTreeMap<String, Sel>> = vec![BTreeMap::new(); n];
    for x in &input.neraca {
        if let Some(&i) = indeks.get(x.kabupaten_kode.as_str())
            && dalam_cakupan(&x.komoditas_kode)
            && x.ton.is_finite()
            && x.delta_harga_pct.is_finite()
        {
            sel[i].insert(
                x.komoditas_kode.clone(),
                Sel {
                    ton: x.ton,
                    delta: x.delta_harga_pct,
                },
            );
        }
    }
    let mut terpakai: HashSet<(usize, String)> = HashSet::new();
    for u in &p.penyesuaian {
        let kab = u.kabupaten_kode.trim();
        let kom = u
            .komoditas_kode
            .as_deref()
            .or(p.komoditas.as_deref())
            .map(str::trim);
        let Some(kom) = kom else {
            return Err(salah(format!("penyesuaian {kab} memerlukan komoditas_kode")));
        };
        if !dalam_cakupan(kom) {
            return Err(salah(format!(
                "komoditas {kom} pada penyesuaian tidak punya neraca di periode ini"
            )));
        }
        let Some(&i) = indeks.get(kab) else {
            return Err(salah(format!("wilayah {kab} pada penyesuaian tidak dikenal")));
        };
        if !u.ton.is_finite() || u.ton.abs() > 1_000_000.0 {
            return Err(salah(format!("penyesuaian {kab} di luar rentang")));
        }
        if !terpakai.insert((i, kom.to_string())) {
            return Err(salah(format!("penyesuaian {kab}/{kom} diisi lebih dari sekali")));
        }
        let semua: Vec<(f64, f64)> = sel
            .iter()
            .filter_map(|m| m.get(kom))
            .map(|s| (s.ton, s.delta))
            .collect();
        let median = rasio_median(&semua);
        let s = sel[i]
            .entry(kom.to_string())
            .or_insert(Sel { ton: 0.0, delta: 0.0 });
        let rasio = if s.ton.abs() >= AMBANG_SEIMBANG_TON && s.delta.is_finite() && -s.delta / s.ton > 0.0 {
            Some(-s.delta / s.ton)
        } else {
            median
        };
        s.ton += u.ton;
        if let Some(r) = rasio {
            s.delta = (-r * s.ton).clamp(-BATAS_DELTA_PCT, BATAS_DELTA_PCT);
        }
    }

    // Disruptions, real and simulated.
    let mut faktor: HashMap<String, f64> = HashMap::new();
    let mut gangguan_kab: Vec<Vec<String>> = vec![Vec::new(); n];
    let mut faktor_kab = vec![1.0f64; n];
    for g in &input.gangguan {
        if let Some(&i) = indeks.get(g.kabupaten_kode.as_str()) {
            let f = faktor_gangguan(&g.tingkat);
            faktor_kab[i] = faktor_kab[i].min(f);
            let teks = if g.tingkat == "TUTUP_TOTAL" {
                "tertutup total"
            } else {
                "terhambat"
            };
            gangguan_kab[i].push(format!("{} ({teks})", g.judul));
        }
    }
    if p.gangguan_tambahan.len() > n.max(1) {
        return Err(salah("gangguan_tambahan melebihi jumlah kab/kota"));
    }
    let mut gangguan_skenario: Vec<String> = Vec::new();
    for k in &p.gangguan_tambahan {
        let k = k.trim();
        let Some(&i) = indeks.get(k) else {
            return Err(salah(format!("wilayah {k} pada gangguan_tambahan tidak dikenal")));
        };
        if gangguan_skenario.iter().any(|x| x == k) {
            continue;
        }
        gangguan_skenario.push(k.to_string());
        faktor_kab[i] = faktor_kab[i].min(FAKTOR_TUTUP_TOTAL);
        gangguan_kab[i].push("skenario simulasi: jalan tertutup total".into());
    }
    for (i, f) in faktor_kab.iter().enumerate() {
        if *f < 1.0 {
            faktor.insert(kode[i].clone(), *f);
        }
    }

    let graf = Graf::baru(&kode, &input.tepi, &faktor);
    let lintasan = graf.semua_lintasan();
    let w = graf.bobot();

    // Pressure per regency and commodity.
    let segar = |t: NaiveDate, umur: i64| t <= input.acuan && t >= input.acuan - Duration::days(umur);
    let ambil = |daftar: &[PerubahanHarga], umur: i64| -> HashMap<(usize, String), f64> {
        daftar
            .iter()
            .filter(|x| {
                x.perubahan_pct.is_finite() && segar(x.tanggal, umur) && dalam_cakupan(&x.komoditas_kode)
            })
            .filter_map(|x| {
                indeks
                    .get(x.kabupaten_kode.as_str())
                    .map(|&i| ((i, x.komoditas_kode.clone()), x.perubahan_pct))
            })
            .collect()
    };
    let proyeksi = ambil(&input.proyeksi, MAKS_UMUR_PROYEKSI_HARI);
    let aktual = ambil(&input.harga_aktual, MAKS_UMUR_HARGA_HARI);
    let proyeksi_basi = input
        .proyeksi
        .iter()
        .filter(|x| !segar(x.tanggal, MAKS_UMUR_PROYEKSI_HARI))
        .count();
    let tekanan: Vec<BTreeMap<String, TekananSel>> = (0..n)
        .map(|i| {
            cakupan
                .iter()
                .filter_map(|c| {
                    let kunci = (i, c.clone());
                    let t = if let Some(v) = proyeksi.get(&kunci) {
                        TekananSel {
                            pct: *v,
                            sumber: SumberTekanan::ProyeksiMl,
                        }
                    } else if let Some(v) = aktual.get(&kunci) {
                        TekananSel {
                            pct: *v,
                            sumber: SumberTekanan::HargaAktual,
                        }
                    } else {
                        let s = sel[i].get(c)?;
                        TekananSel {
                            pct: s.delta,
                            sumber: SumberTekanan::Neraca,
                        }
                    };
                    Some((c.clone(), t))
                })
                .collect()
        })
        .collect();
    let tekanan_kab: Vec<f64> = tekanan
        .iter()
        .map(|m| {
            let bobot: f64 = m.keys().map(|c| bobot_ihk(c)).sum();
            if bobot > 0.0 {
                m.iter().map(|(c, t)| bobot_ihk(c) * t.pct).sum::<f64>() / bobot
            } else {
                0.0
            }
        })
        .collect();
    let tekanan_sel = |i: usize, c: &str| tekanan.get(i).and_then(|m| m.get(c)).map_or(0.0, |t| t.pct);

    // Spatial structure.
    let global = moran_global(&tekanan_kab, &w);
    let lokal = moran_lokal(&tekanan_kab, &w);
    let rambatan: Vec<f64> = w
        .iter()
        .map(|baris| baris.iter().map(|&(j, wij)| wij * tekanan_kab[j]).sum())
        .collect();
    let ton_kab: Vec<f64> = sel.iter().map(|m| m.values().map(|s| s.ton).sum()).collect();
    let status_kab: Vec<StatusNeraca> = ton_kab.iter().map(|t| StatusNeraca::dari_ton(*t)).collect();

    // Plan per commodity: fastest surplus first, then cold storage.
    let batas = Batas {
        tarif_ton_km: p.tarif_ton_km,
        maks_jam: p.maks_jam,
    };
    let lintas = |a: usize, b: usize| lintasan.get(a).and_then(|r| r.get(b)).and_then(Option::as_ref);
    let jalur = |a: &str, b: &str| -> Option<Jalur> {
        let (ia, ib) = (*indeks.get(a)?, *indeks.get(b)?);
        lintas(ia, ib).map(|l| Jalur { km: l.km, jam: l.jam })
    };
    let titik_kab = |i: usize| {
        input
            .wilayah
            .get(i)
            .map_or([0.0, 0.0], |w| [w.titik.lng, w.titik.lat])
    };
    let koordinat = |l: &Lintasan| -> Vec<[f64; 2]> {
        let mut k = vec![titik_kab(l.simpul[0])];
        for s in &l.langkah {
            k.extend(s.titik_antara.iter().map(|t| [t.lng, t.lat]));
            k.push(titik_kab(s.ke));
        }
        k
    };
    let mut aliran: Vec<Aliran> = Vec::new();
    let mut lepas: BTreeMap<String, Vec<Lepas>> = BTreeMap::new();
    let mut sisa_kebutuhan: BTreeMap<(usize, String), f64> = BTreeMap::new();
    let mut tak_terjangkau: HashSet<(usize, String)> = HashSet::new();
    for c in &cakupan {
        let saldo: Vec<(String, f64)> = (0..n)
            .filter_map(|i| sel[i].get(c).map(|s| (kode[i].clone(), s.ton)))
            .collect();
        let (pasokan, kebutuhan) = pisah_posisi(&saldo);
        let rencana = optimalkan_waktu(&pasokan, &kebutuhan, jalur, batas);
        let mut masuk: Vec<Aliran> = Vec::new();
        for a in &rencana.alokasi {
            let (Some(&ia), Some(&ib)) = (
                indeks.get(a.asal_kode.as_str()),
                indeks.get(a.tujuan_kode.as_str()),
            ) else {
                continue;
            };
            let Some(l) = lintas(ia, ib) else { continue };
            masuk.push(Aliran {
                asal_kode: a.asal_kode.clone(),
                asal_nama: nama_kab(ia),
                tujuan_kode: a.tujuan_kode.clone(),
                tujuan_nama: nama_kab(ib),
                komoditas_kode: c.clone(),
                komoditas_nama: nama_kom(c),
                volume_ton: a.volume_ton,
                jarak_km: a.jarak_km,
                jam_tempuh: a.jam_tempuh,
                biaya_rp: a.biaya,
                moda: l.moda,
                jalur: l.simpul.iter().map(|&s| kode[s].clone()).collect(),
                koordinat: koordinat(l),
            });
        }
        aliran.extend(masuk);

        // The nearest operating cold storage releases its stock for what the surplus could not cover.
        let mut stok: Vec<(usize, &StokCs, f64)> = input
            .stok_cs
            .iter()
            .filter(|s| s.komoditas_kode == *c && s.ton.is_finite() && s.ton >= TON_DERAU)
            .filter_map(|s| indeks.get(s.kabupaten_kode.as_str()).map(|&i| (i, s, s.ton)))
            .collect();
        let mut kurang: Vec<(usize, f64)> = rencana
            .belum_terpenuhi
            .iter()
            .filter_map(|x| indeks.get(x.kode.as_str()).map(|&i| (i, x.ton)))
            .collect();
        kurang.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        for (k, mut perlu) in kurang {
            let mut calon: Vec<(usize, f64, f64)> = stok
                .iter()
                .enumerate()
                .filter_map(|(x, (asal, _, sisa))| {
                    let l = lintas(*asal, k)?;
                    (*sisa >= TON_DERAU && (batas.maks_jam <= 0.0 || l.jam <= batas.maks_jam))
                        .then_some((x, l.jam, l.km))
                })
                .collect();
            calon.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            for (x, jam, km) in calon {
                if perlu < TON_DERAU {
                    break;
                }
                let ambil = (perlu.min(stok[x].2) * 10.0).floor() / 10.0;
                if ambil < TON_DERAU {
                    continue;
                }
                stok[x].2 -= ambil;
                perlu -= ambil;
                lepas.entry(c.clone()).or_default().push(Lepas {
                    kab: k,
                    asal_kab: stok[x].0,
                    cs_nama: stok[x].1.nama.clone(),
                    ton: bulat(ambil, 1),
                    jam: bulat(jam, 1),
                    biaya: (ambil * km * batas.tarif_ton_km).round() as i64,
                });
            }
            if perlu >= TON_DERAU {
                sisa_kebutuhan.insert((k, c.clone()), bulat(perlu, 1));
                let ada_sumber = pasokan.iter().any(|s| {
                    indeks
                        .get(s.kode.as_str())
                        .and_then(|&a| lintas(a, k))
                        .is_some_and(|l| batas.maks_jam <= 0.0 || l.jam <= batas.maks_jam)
                });
                if !ada_sumber {
                    tak_terjangkau.insert((k, c.clone()));
                }
            }
        }
    }
    aliran.sort_by(|a, b| {
        (
            &a.komoditas_kode,
            std::cmp::Reverse(a.biaya_rp),
            &a.asal_kode,
            &a.tujuan_kode,
        )
            .cmp(&(
                &b.komoditas_kode,
                std::cmp::Reverse(b.biaya_rp),
                &b.asal_kode,
                &b.tujuan_kode,
            ))
    });

    // Packages per regency and commodity.
    let mut paket: Vec<(f64, Paket)> = Vec::new();
    for i in 0..n {
        for c in &cakupan {
            let s = sel[i].get(c).copied();
            let defisit = s.map_or(0.0, |s| (-s.ton).max(0.0));
            let defisit = if defisit >= TON_DERAU { defisit } else { 0.0 };
            let t = tekanan_sel(i, c);
            if defisit <= 0.0 && t < AMBANG_TEKANAN_PCT {
                continue;
            }
            let wc = bobot_ihk(c);
            let harga_acuan = komoditas.get(c.as_str()).map_or(0.0, |k| k.harga_acuan);
            let nama_c = nama_kom(c);
            let mut langkah: Vec<Langkah> = Vec::new();
            let masuk: Vec<&Aliran> = aliran
                .iter()
                .filter(|a| a.tujuan_kode == kode[i] && a.komoditas_kode == *c)
                .collect();
            for a in &masuk {
                langkah.push(Langkah {
                    jenis: JenisLangkah::Redistribusi,
                    judul: format!(
                        "Redistribusi {} ton dari {}",
                        desimal(a.volume_ton, 1),
                        a.asal_nama
                    ),
                    rincian: format!(
                        "Kirim {} ton {} dari {} ke {} lewat {} ({} km, ±{} jam), ongkos angkut ±Rp {}.",
                        desimal(a.volume_ton, 1),
                        nama_c,
                        a.asal_nama,
                        a.tujuan_nama,
                        teks_moda(a.moda),
                        desimal(a.jarak_km, 1),
                        desimal(a.jam_tempuh, 1),
                        ribuan(a.biaya_rp)
                    ),
                    volume_ton: Some(a.volume_ton),
                    asal_kode: Some(a.asal_kode.clone()),
                    jam_tempuh: Some(a.jam_tempuh),
                    biaya_rp: Some(a.biaya_rp),
                });
            }
            let dilepas: Vec<&Lepas> = lepas
                .get(c)
                .into_iter()
                .flatten()
                .filter(|l| l.kab == i)
                .collect();
            for l in &dilepas {
                langkah.push(Langkah {
                    jenis: JenisLangkah::ColdStorage,
                    judul: format!("Lepas {} ton stok {}", desimal(l.ton, 1), l.cs_nama),
                    rincian: format!(
                        "Keluarkan {} ton {} dari {} ({}), ±{} jam ke {}.",
                        desimal(l.ton, 1),
                        nama_c,
                        l.cs_nama,
                        nama_kab(l.asal_kab),
                        desimal(l.jam, 1),
                        nama_kab(i)
                    ),
                    volume_ton: Some(l.ton),
                    asal_kode: Some(kode[l.asal_kab].clone()),
                    jam_tempuh: Some(l.jam),
                    biaya_rp: Some(l.biaya),
                });
            }
            let tertutup: f64 =
                masuk.iter().map(|a| a.volume_ton).sum::<f64>() + dilepas.iter().map(|l| l.ton).sum::<f64>();
            let sisa = sisa_kebutuhan.get(&(i, c.clone())).copied().unwrap_or(0.0);
            if sisa >= TON_DERAU {
                let selisih = t.max(s.map_or(0.0, |s| s.delta)).max(0.0);
                let biaya = (harga_acuan > 0.0)
                    .then(|| (sisa * 1000.0 * harga_acuan * selisih / 100.0).round() as i64);
                langkah.push(Langkah {
                    jenis: JenisLangkah::OperasiPasar,
                    judul: format!("Operasi pasar {} ton {}", desimal(sisa, 1), nama_c),
                    rincian: format!(
                        "Sisa defisit {} ton belum tertutup surplus tetangga maupun cold storage; gelar operasi pasar/SPHP bersama Bulog dan distributor di {}.",
                        desimal(sisa, 1),
                        nama_kab(i)
                    ),
                    volume_ton: Some(sisa),
                    asal_kode: None,
                    jam_tempuh: None,
                    biaya_rp: biaya,
                });
            } else if defisit <= 0.0 {
                langkah.push(Langkah {
                    jenis: JenisLangkah::OperasiPasar,
                    judul: format!("Pasar murah {nama_c}"),
                    rincian: format!(
                        "Harga {} di {} naik {}% {}; gelar pasar murah dan pantau rantai pasok untuk meredam ekspektasi.",
                        nama_c,
                        nama_kab(i),
                        desimal(t, 1),
                        if tanpa_neraca { "(neraca pasokan belum diisi)" } else { "tanpa defisit neraca" }
                    ),
                    volume_ton: None,
                    asal_kode: None,
                    jam_tempuh: None,
                    biaya_rp: None,
                });
                let terdekat = (0..n)
                    .filter(|&j| j != i && sel[j].get(c).is_some_and(|s| s.ton > AMBANG_SEIMBANG_TON))
                    .filter_map(|j| lintas(j, i).map(|l| (j, l.jam)))
                    .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                if let Some((j, jam)) = terdekat {
                    langkah.push(Langkah {
                        jenis: JenisLangkah::Mitigasi,
                        judul: format!("Siagakan pasokan dari {}", nama_kab(j)),
                        rincian: format!(
                            "{} surplus {} dan terjangkau ±{} jam; siapkan kontrak pasokan bila kenaikan harga berlanjut.",
                            nama_kab(j),
                            nama_c,
                            desimal(jam, 1)
                        ),
                        volume_ton: None,
                        asal_kode: Some(kode[j].clone()),
                        jam_tempuh: Some(bulat(jam, 1)),
                        biaya_rp: None,
                    });
                }
            }
            for a in &masuk {
                let per_ton = if a.volume_ton > 0.0 {
                    a.biaya_rp as f64 / a.volume_ton
                } else {
                    0.0
                };
                if a.jam_tempuh > JAM_SUBSIDI_ONGKOS
                    || a.moda != Moda::Darat
                    || per_ton > BIAYA_PER_TON_SUBSIDI
                {
                    langkah.push(Langkah {
                        jenis: JenisLangkah::SubsidiOngkos,
                        judul: format!("Subsidi ongkos angkut dari {}", a.asal_nama),
                        rincian: format!(
                            "Rute {} ±{} jam (Rp {}/ton); tanggung {}% ongkos agar harga di {} tidak naik karena biaya angkut.",
                            teks_moda(a.moda),
                            desimal(a.jam_tempuh, 1),
                            ribuan(per_ton.round() as i64),
                            (PORSI_SUBSIDI_ONGKOS * 100.0).round(),
                            a.tujuan_nama
                        ),
                        volume_ton: Some(a.volume_ton),
                        asal_kode: Some(a.asal_kode.clone()),
                        jam_tempuh: Some(a.jam_tempuh),
                        biaya_rp: Some((a.biaya_rp as f64 * PORSI_SUBSIDI_ONGKOS).round() as i64),
                    });
                }
            }
            if !gangguan_kab[i].is_empty() {
                langkah.push(Langkah {
                    jenis: JenisLangkah::Mitigasi,
                    judul: "Buka jalur alternatif dan kawal pengiriman".into(),
                    rincian: format!(
                        "Gangguan jalan aktif: {}. Koordinasikan PUPR/BPBD untuk jalur alternatif, dahulukan truk pangan, dan tambah stok penyangga.",
                        gangguan_kab[i].join("; ")
                    ),
                    volume_ton: None,
                    asal_kode: None,
                    jam_tempuh: None,
                    biaya_rp: None,
                });
            }
            if !graf.punya_darat(i) || masuk.iter().any(|a| a.moda != Moda::Darat) {
                langkah.push(Langkah {
                    jenis: JenisLangkah::Mitigasi,
                    judul: "Amankan jadwal kapal dan stok penyangga".into(),
                    rincian: format!(
                        "Pasokan {} ke {} bergantung pada penyeberangan laut; pastikan slot muatan pangan di kapal dan stok penyangga untuk dua minggu bila cuaca buruk.",
                        nama_c,
                        nama_kab(i)
                    ),
                    volume_ton: None,
                    asal_kode: None,
                    jam_tempuh: None,
                    biaya_rp: None,
                });
            }
            if tak_terjangkau.contains(&(i, c.clone())) {
                langkah.push(Langkah {
                    jenis: JenisLangkah::Mitigasi,
                    judul: "Datangkan pasokan dari luar daerah".into(),
                    rincian: if batas.maks_jam > 0.0 {
                        format!(
                            "Tidak ada surplus {} yang terjangkau dalam {} jam; ajukan pasokan dari Bulog/provinsi tetangga.",
                            nama_c,
                            desimal(batas.maks_jam, 1)
                        )
                    } else {
                        format!("Tidak ada surplus {nama_c} yang terhubung; ajukan pasokan dari Bulog/provinsi tetangga.")
                    },
                    volume_ton: None,
                    asal_kode: None,
                    jam_tempuh: None,
                    biaya_rp: None,
                });
            }
            let delta = s.map_or(0.0, |s| s.delta).max(0.0);
            let turun_harga = if defisit > 0.0 {
                delta * (tertutup / defisit).min(1.0) * p.efektivitas
            } else {
                0.0
            };
            let sumber = tekanan.get(i).and_then(|m| m.get(c)).map(|x| x.sumber);
            let kartu_utama = input
                .kartu
                .iter()
                .filter(|k| k.kabupaten_kode == kode[i] && k.komoditas_kode == *c && !k.ringkasan.is_empty())
                .max_by(|a, b| a.skor.total_cmp(&b.skor));
            let penyebab_utama = if defisit > 0.0 {
                format!(
                    "Defisit {} {} ton (neraca {})",
                    nama_c,
                    desimal(defisit, 1),
                    input.periode.format("%m/%Y")
                )
            } else if let Some(k) = kartu_utama {
                k.ringkasan.clone()
            } else {
                match sumber {
                    Some(SumberTekanan::ProyeksiMl) => format!(
                        "Proyeksi ML: harga {} naik {}% dalam 30 hari",
                        nama_c,
                        desimal(t, 1)
                    ),
                    Some(SumberTekanan::HargaAktual) => {
                        format!("Harga {} naik {}% dalam 30 hari terakhir", nama_c, desimal(t, 1))
                    }
                    _ => format!("Tekanan harga {} {}% dari neraca pasokan", nama_c, desimal(t, 1)),
                }
            };
            let urgensi = t.max(if defisit > 0.0 { delta } else { 0.0 }).max(0.0) * wc;
            paket.push((
                urgensi,
                Paket {
                    kabupaten_kode: kode[i].clone(),
                    kabupaten_nama: nama_kab(i),
                    komoditas_kode: c.clone(),
                    komoditas_nama: nama_c,
                    prioritas: 0,
                    tekanan_pct: bulat(t, 2),
                    tekanan_neraca_pct: bulat(if defisit > 0.0 { delta } else { 0.0 }, 2),
                    status_neraca: StatusNeraca::dari_ton(s.map_or(0.0, |s| s.ton)),
                    defisit_ton: bulat(defisit, 1),
                    penyebab_utama,
                    langkah,
                    estimasi: Estimasi {
                        penurunan_harga_pct: bulat(turun_harga, 2),
                        penurunan_inflasi_kab_pp: bulat(turun_harga * wc, 4),
                    },
                },
            ));
        }
    }
    paket.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then(b.1.defisit_ton.total_cmp(&a.1.defisit_ton))
            .then_with(|| {
                (&a.1.kabupaten_kode, &a.1.komoditas_kode).cmp(&(&b.1.kabupaten_kode, &b.1.komoditas_kode))
            })
    });
    let paket: Vec<Paket> = paket
        .into_iter()
        .enumerate()
        .map(|(x, (_, mut pk))| {
            pk.prioritas = u32::try_from(x + 1).unwrap_or(u32::MAX);
            pk
        })
        .collect();

    // Impact roll-up: regency → province (population share) → nation (basis points).
    let turun_kab: Vec<f64> = (0..n)
        .map(|i| {
            paket
                .iter()
                .filter(|pk| pk.kabupaten_kode == kode[i])
                .map(|pk| pk.estimasi.penurunan_inflasi_kab_pp)
                .sum()
        })
        .collect();
    let penduduk_dikenal: f64 = input
        .wilayah
        .iter()
        .filter_map(|w| w.penduduk)
        .filter(|v| *v > 0.0)
        .sum();
    let penduduk_prov = input
        .penduduk_provinsi
        .filter(|v| *v > 0.0)
        .or((penduduk_dikenal > 0.0).then_some(penduduk_dikenal));
    let porsi = |i: usize| match (input.wilayah[i].penduduk.filter(|v| *v > 0.0), penduduk_prov) {
        (Some(pk), Some(pp)) => pk / pp,
        _ => 1.0 / n.max(1) as f64,
    };
    let provinsi_pp: f64 = (0..n).map(|i| turun_kab[i] * porsi(i)).sum();
    let nasional_bps = match (penduduk_prov, input.penduduk_nasional.filter(|v| *v > 0.0)) {
        (Some(pp), Some(pn)) => provinsi_pp * pp / pn * 100.0,
        _ => 0.0,
    };
    let ada_penduduk = input.wilayah.iter().all(|w| w.penduduk.is_some_and(|v| v > 0.0));
    let mut catatan = String::from(
        "Estimasi, bukan rilis resmi BPS. Penurunan inflasi kab/kota (poin persen MoM) = penurunan harga × bobot IHK asumsi; \
         provinsi = Σ kab/kota × porsi penduduk SP2020; nasional (basis poin) = provinsi × porsi penduduk Aceh terhadap Indonesia × 100.",
    );
    if !ada_penduduk {
        catatan.push_str(" Sebagian kab/kota tanpa data penduduk diberi porsi rata.");
    }
    if input.penduduk_nasional.is_none() {
        catatan.push_str(" Penduduk nasional belum tersedia sehingga andil nasional 0.");
    }

    // Regencies.
    let wilayah_hasil: Vec<WilayahHasil> = (0..n)
        .map(|i| {
            let w0 = &input.wilayah[i];
            let m = &tekanan[i];
            let proksi: f64 = m.iter().map(|(c, t)| bobot_ihk(c) * t.pct).sum();
            let (inflasi_mtm, yoy, metode) = match &w0.inflasi_resmi {
                Some(r) => (r.mtm, r.yoy, MetodeInflasi::BpsResmi),
                None => (proksi, None, MetodeInflasi::ProksiHargaPangan),
            };
            let mut pemicu: Vec<(&String, f64)> = m
                .iter()
                .filter(|(c, t)| {
                    t.pct >= AMBANG_TEKANAN_PCT
                        || sel[i].get(*c).is_some_and(|s| s.ton < -AMBANG_SEIMBANG_TON)
                })
                .map(|(c, t)| {
                    (
                        c,
                        t.pct.max(sel[i].get(c).map_or(0.0, |s| s.delta)).max(0.0) * bobot_ihk(c),
                    )
                })
                .collect();
            pemicu.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
            let tetangga: Vec<TetanggaHasil> = graf
                .tetangga(i)
                .into_iter()
                .map(|t| TetanggaHasil {
                    kode: kode[t.indeks].clone(),
                    nama: nama_kab(t.indeks),
                    jenis: t.moda,
                    jam_tempuh: bulat(t.jam, 1),
                    bobot: bulat(t.bobot, 3),
                    status_neraca: status_kab[t.indeks],
                })
                .collect();
            let l = lokal.get(i).copied();
            let (z, lag) = l.map_or((0.0, 0.0), |l| (l.z, l.lag_z));
            let porsi_defisit: f64 = sel[i]
                .iter()
                .filter(|(_, s)| s.ton < -AMBANG_SEIMBANG_TON)
                .map(|(c, _)| bobot_relatif(c))
                .sum();
            let akses = if faktor_kab[i] <= FAKTOR_TUTUP_TOTAL {
                1.0
            } else if faktor_kab[i] < 1.0 {
                0.6
            } else if !graf.punya_darat(i) {
                0.4
            } else {
                0.0
            };
            let skor = 100.0
                * (0.45 * (tekanan_kab[i] / 5.0).clamp(0.0, 1.0)
                    + 0.2 * (rambatan[i] / 5.0).clamp(0.0, 1.0)
                    + 0.25 * porsi_defisit.clamp(0.0, 1.0)
                    + 0.1 * akses);
            WilayahHasil {
                kode: kode[i].clone(),
                nama: w0.nama.clone(),
                lat: w0.titik.lat,
                lng: w0.titik.lng,
                tekanan_pct: bulat(tekanan_kab[i], 2),
                inflasi_mtm_pct: bulat(inflasi_mtm, 3),
                inflasi_yoy_pct: yoy.map(|v| bulat(v, 2)),
                metode_inflasi: metode,
                z: bulat(z, 3),
                lag_z: bulat(lag, 3),
                moran_i_lokal: bulat(l.map_or(0.0, |l| l.nilai), 3),
                kategori: kategori(z, lag, status_kab[i] == StatusNeraca::Surplus),
                skor_rambatan: bulat(rambatan[i], 2),
                skor_risiko: skor.round().clamp(0.0, 100.0) as u8,
                status_neraca: status_kab[i],
                surplus_defisit_ton: bulat(ton_kab[i], 1),
                komoditas_pemicu: pemicu.iter().take(3).map(|(c, _)| (*c).clone()).collect(),
                penyebab: penyebab_kab(
                    i,
                    &PenyebabKonteks {
                        kode: &kode,
                        sel: &sel,
                        tekanan: &tekanan,
                        rambatan: rambatan[i],
                        lag_z: lag,
                        tetangga_teratas: graf
                            .tetangga(i)
                            .into_iter()
                            .max_by(|a, b| {
                                (a.bobot * tekanan_kab[a.indeks])
                                    .total_cmp(&(b.bobot * tekanan_kab[b.indeks]))
                            })
                            .map(|t| nama_kab(t.indeks)),
                        gangguan: &gangguan_kab[i],
                        hanya_laut: !graf.punya_darat(i) && !graf.tetangga(i).is_empty(),
                        kartu: &input.kartu,
                        nama_kom: &nama_kom,
                        bobot_relatif: &bobot_relatif,
                    },
                ),
                tetangga,
                penduduk: w0.penduduk,
                porsi_penduduk: bulat(porsi(i), 5),
                rincian_tekanan: m
                    .iter()
                    .map(|(c, t)| TekananKomoditas {
                        komoditas_kode: c.clone(),
                        tekanan_pct: bulat(t.pct, 2),
                        sumber: t.sumber,
                        surplus_defisit_ton: sel[i].get(c).map(|s| bulat(s.ton, 1)),
                    })
                    .collect(),
            }
        })
        .collect();

    let total_volume: f64 = aliran.iter().map(|a| a.volume_ton).sum();
    let total_biaya: i64 = aliran.iter().map(|a| a.biaya_rp).sum();
    let volume_cs: f64 = lepas.values().flatten().map(|l| l.ton).sum();
    let belum: f64 = sisa_kebutuhan.values().sum();

    let mut asumsi = vec![
        "Bobot IHK per komoditas adalah ASUMSI perencanaan (BOBOT_IHK_KOMODITAS_ASUMSI), bukan bobot resmi BPS; ganti dengan bobot SBH BPS bila sudah tersedia.".to_string(),
        "Bobot kab/kota ke provinsi memakai jumlah penduduk SP2020 (BPS) sebagai proksi bobot konsumsi; provinsi ke nasional memakai porsi penduduk Aceh terhadap Indonesia.".into(),
        format!(
            "Penurunan harga = kenaikan harga akibat neraca (delta_harga_pct) × min(1, volume tertutup / defisit) × efektivitas {}.",
            desimal(p.efektivitas, 2)
        ),
        "Hanya volume fisik (redistribusi antar-daerah dan pelepasan cold storage) yang dihitung dampaknya; operasi pasar, subsidi ongkos, dan mitigasi direkomendasikan tanpa klaim dampak tambahan.".into(),
        "Kapasitas kirim daerah asal = surplus neraca; harga di daerah asal dianggap tetap stabil setelah mengirim.".into(),
        "Waktu tempuh darat = jarak antar-pusat wilayah × 1,35 pada 45 km/jam; laut = layar + tunggu + bongkar muat. Ruas yang menyentuh daerah bergangguan dibagi faktor 0,5 (tutup total) atau 0,75 (terhambat) sebagai asumsi jalan memutar.".into(),
        format!(
            "Tarif angkut Rp {}/ton-km; subsidi ongkos {}% untuk rute > {} jam, lewat laut, atau > Rp {}/ton. Biaya operasi pasar = volume sisa × harga acuan × kenaikan harga (subsidi selisih harga).",
            ribuan(p.tarif_ton_km.round() as i64),
            (PORSI_SUBSIDI_ONGKOS * 100.0).round(),
            desimal(JAM_SUBSIDI_ONGKOS, 0),
            ribuan(BIAYA_PER_TON_SUBSIDI as i64)
        ),
        "Inflasi kab/kota tanpa rilis BPS memakai proksi harga pangan: Σ perubahan harga bulanan komoditas × bobot IHK asumsi (andil pangan strategis, poin persen).".into(),
    ];
    if input.sumber_neraca.iter().any(|s| s == "DEMO") {
        asumsi.push(format!(
            "Neraca wilayah periode {} masih bersumber DEMO; angka surplus/defisit bersifat ilustratif sampai neraca resmi dimuat.",
            input.periode.format("%m/%Y")
        ));
    }
    if tanpa_neraca {
        asumsi.push(format!(
            "Neraca wilayah periode {} belum tersedia: tekanan, rambatan, dan dampak dihitung dari proyeksi ML dan perubahan harga aktual; rencana penyaluran ton tidak dihitung tanpa neraca surplus/defisit.",
            input.periode.format("%m/%Y")
        ));
    }
    if proyeksi_basi > 0 && proyeksi.is_empty() {
        asumsi.push(format!(
            "Proyeksi ML lebih tua dari {MAKS_UMUR_PROYEKSI_HARI} hari sebelum {} sehingga tidak dipakai; tekanan memakai harga aktual atau neraca.",
            input.acuan
        ));
    }
    if !p.penyesuaian.is_empty() {
        asumsi.push("Pada simulasi, kenaikan harga akibat neraca diskalakan sebanding perubahan tonase (rasio delta harga per ton kab/kota itu, atau median komoditas).".into());
    }

    Ok(HasilPemerataan {
        periode: input.periode,
        dibuat_pada: input.dibuat_pada,
        cakupan_komoditas: cakupan.clone(),
        metode: Metode {
            tekanan: format!(
                "Perubahan harga ±30 hari per komoditas: proyeksi ML h=30 terhadap harga terakhir bila ada model yang terpilih dan basisnya ≤ {MAKS_UMUR_PROYEKSI_HARI} hari, \
                 lalu perubahan harga aktual 30 hari (PIHPS/harga lapangan tervalidasi, ≤ {MAKS_UMUR_HARGA_HARI} hari), lalu delta_harga_pct neraca; \
                 dirata-rata tertimbang bobot IHK asumsi."
            ),
            bobot_wilayah: "w_ij ∝ 1/jam tempuh tercepat (darat atau laut) antar kab/kota bertetangga, × 0,5 bila salah satu ujung tertutup total \
                            (0,75 bila terhambat), dinormalisasi per baris."
                .into(),
            bobot_komoditas: "BOBOT_IHK_KOMODITAS_ASUMSI (asumsi perencanaan, bukan bobot resmi BPS).".into(),
            elastisitas: format!(
                "Penurunan harga = delta_harga_pct × min(1, volume/defisit) × efektivitas ({}).",
                desimal(p.efektivitas, 2)
            ),
            rambatan: "Moran's I global (z normal, p dua sisi) dan lokal (LISA, z = (x − rata-rata)/sd); skor_rambatan = Σ_j w_ij × tekanan_j (%). \
                       EPICENTER: z ≥ 0,5 dan z ≥ lag; PENYANGGA_SURPLUS: surplus dan z < 0,5; TERDAMPAK_RAMBATAN: lag ≥ 0,5 dan lag > z; selainnya NETRAL."
                .into(),
        },
        asumsi,
        moran_global: MoranRingkas {
            nilai: bulat(global.map_or(0.0, |m| m.nilai), 4),
            z: bulat(global.map_or(0.0, |m| m.z), 3),
            p_kira: bulat(global.map_or(1.0, |m| m.p), 4),
            interpretasi: interpretasi(global.as_ref()),
        },
        wilayah: wilayah_hasil,
        aliran,
        paket,
        dampak: Dampak {
            per_kabupaten: (0..n).map(|i| DampakKab { kode: kode[i].clone(), penurunan_inflasi_pp: bulat(turun_kab[i], 4) }).collect(),
            provinsi_pp: bulat(provinsi_pp, 4),
            nasional_bps: bulat(nasional_bps, 3),
            catatan,
        },
        neraca_tersedia: !tanpa_neraca,
        ringkasan: Ringkasan {
            total_volume_ton: bulat(total_volume, 1),
            total_biaya_rp: total_biaya,
            volume_cold_storage_ton: bulat(volume_cs, 1),
            belum_terpenuhi_ton: bulat(belum, 1),
        },
        skenario: None,
    })
}

struct PenyebabKonteks<'a> {
    kode: &'a [String],
    sel: &'a [BTreeMap<String, Sel>],
    tekanan: &'a [BTreeMap<String, TekananSel>],
    rambatan: f64,
    lag_z: f64,
    tetangga_teratas: Option<String>,
    gangguan: &'a [String],
    hanya_laut: bool,
    kartu: &'a [KartuPenyebab],
    nama_kom: &'a dyn Fn(&str) -> String,
    bobot_relatif: &'a dyn Fn(&str) -> f64,
}

/// Up to four causes with relative, indicative weights that sum to about 1.
fn penyebab_kab(i: usize, k: &PenyebabKonteks<'_>) -> Vec<Penyebab> {
    let mut calon: Vec<(String, String, f64)> = Vec::new();
    let mut defisit: Vec<(&String, &Sel)> = k.sel[i]
        .iter()
        .filter(|(_, s)| s.ton < -AMBANG_SEIMBANG_TON)
        .collect();
    defisit.sort_by(|a, b| a.1.ton.total_cmp(&b.1.ton).then(a.0.cmp(b.0)));
    if !defisit.is_empty() {
        let teks: Vec<String> = defisit
            .iter()
            .take(3)
            .map(|(c, s)| format!("{} {} ton", (k.nama_kom)(c), desimal(-s.ton, 1)))
            .collect();
        let raw: f64 = defisit
            .iter()
            .map(|(c, s)| s.delta.max(0.0) * (k.bobot_relatif)(c))
            .sum();
        calon.push((
            "NERACA".into(),
            format!("Defisit pasokan: {}", teks.join(", ")),
            raw.max(0.05),
        ));
    }
    let mut naik: Vec<(&String, &TekananSel)> = k.tekanan[i]
        .iter()
        .filter(|(_, t)| t.sumber != SumberTekanan::Neraca && t.pct >= AMBANG_TEKANAN_PCT)
        .collect();
    naik.sort_by(|a, b| b.1.pct.total_cmp(&a.1.pct).then(a.0.cmp(b.0)));
    if let Some((c, t)) = naik.first() {
        let asal = if t.sumber == SumberTekanan::ProyeksiMl {
            "proyeksi ML 30 hari"
        } else {
            "30 hari terakhir"
        };
        let raw: f64 = naik.iter().map(|(c, t)| t.pct * (k.bobot_relatif)(c)).sum();
        calon.push((
            "TREN".into(),
            format!("Harga {} naik {}% ({asal})", (k.nama_kom)(c), desimal(t.pct, 1)),
            raw,
        ));
    }
    if k.rambatan >= AMBANG_TEKANAN_PCT && k.lag_z > 0.0 {
        let dari = k
            .tetangga_teratas
            .as_deref()
            .map(|n| format!(", terutama dari {n}"))
            .unwrap_or_default();
        calon.push((
            "TETANGGA".into(),
            format!(
                "Tekanan harga kab/kota tetangga rata-rata {}%{dari}",
                desimal(k.rambatan, 1)
            ),
            k.rambatan * 0.5,
        ));
    }
    if !k.gangguan.is_empty() {
        calon.push((
            "LOGISTIK".into(),
            format!("Gangguan jalan: {}", k.gangguan.join("; ")),
            1.0,
        ));
    } else if k.hanya_laut {
        calon.push((
            "LOGISTIK".into(),
            "Hanya terhubung lewat penyeberangan laut".into(),
            0.3,
        ));
    }
    let mut kartu: Vec<&KartuPenyebab> = k
        .kartu
        .iter()
        .filter(|x| {
            x.kabupaten_kode == k.kode[i]
                && !x.ringkasan.is_empty()
                && k.tekanan[i].contains_key(&x.komoditas_kode)
        })
        .collect();
    kartu.sort_by(|a, b| b.skor.total_cmp(&a.skor));
    let mut kelompok_dipakai: HashSet<String> = calon.iter().map(|c| c.0.clone()).collect();
    for x in kartu {
        if kelompok_dipakai.insert(x.kelompok.clone()) {
            let raw = x
                .kontribusi_pct
                .filter(|v| v.is_finite())
                .map_or(x.skor.clamp(0.0, 1.0) * 0.5, |v| {
                    v.abs() * (k.bobot_relatif)(&x.komoditas_kode)
                });
            calon.push((x.kelompok.clone(), x.ringkasan.clone(), raw));
        }
    }
    calon.retain(|c| c.2.is_finite() && c.2 > 0.0);
    calon.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    calon.truncate(4);
    let jumlah: f64 = calon.iter().map(|c| c.2).sum();
    calon
        .into_iter()
        .map(|(kelompok, ringkasan, raw)| Penyebab {
            kelompok,
            ringkasan,
            bobot: bulat(raw / jumlah, 2),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tgl(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn tepi2(a: &str, b: &str, moda: Moda, km: f64, jam: f64) -> [TepiWilayah; 2] {
        let satu = |a: &str, b: &str| TepiWilayah {
            asal: a.into(),
            tujuan: b.into(),
            moda,
            jarak_km: km,
            jam,
            titik_antara: if moda == Moda::Laut {
                vec![Koordinat { lat: 5.0, lng: 95.0 }]
            } else {
                Vec::new()
            },
        };
        [satu(a, b), satu(b, a)]
    }

    fn wil(kode: &str, penduduk: f64) -> WilayahDasar {
        WilayahDasar {
            kode: kode.into(),
            nama: format!("Kab {kode}"),
            titik: Koordinat {
                lat: 4.0,
                lng: 96.0 + kode.len() as f64,
            },
            penduduk: Some(penduduk),
            inflasi_resmi: None,
        }
    }

    fn neraca(kab: &str, kom: &str, ton: f64, delta: f64) -> NeracaKab {
        NeracaKab {
            kabupaten_kode: kab.into(),
            komoditas_kode: kom.into(),
            ton,
            delta_harga_pct: delta,
        }
    }

    /// Chain S1 – D – S2 on land (S1 is 1 h from D, S2 is 2 h), island P by ferry from S2 (5 h).
    /// Rice: D short 30 t (+3% price), P short 10 t (+2%); S1 has 20 t spare, S2 50 t.
    fn contoh() -> InputPemerataan {
        let mut tepi = Vec::new();
        tepi.extend(tepi2("S1", "D", Moda::Darat, 45.0, 1.0));
        tepi.extend(tepi2("D", "S2", Moda::Darat, 90.0, 2.0));
        tepi.extend(tepi2("S2", "P", Moda::Laut, 60.0, 5.0));
        InputPemerataan {
            periode: tgl("2026-11-01"),
            acuan: tgl("2026-11-30"),
            dibuat_pada: DateTime::from_timestamp(1_800_000_000, 0).unwrap(),
            wilayah: vec![
                wil("S1", 100.0),
                wil("D", 200.0),
                wil("S2", 100.0),
                wil("P", 100.0),
            ],
            penduduk_provinsi: Some(500.0),
            penduduk_nasional: Some(50_000.0),
            tepi,
            gangguan: Vec::new(),
            komoditas: vec![KomoditasDasar {
                kode: "BRS-MED".into(),
                nama: "Beras medium".into(),
                harga_acuan: 13_900.0,
            }],
            neraca: vec![
                neraca("S1", "BRS-MED", 20.0, -0.5),
                neraca("D", "BRS-MED", -30.0, 3.0),
                neraca("S2", "BRS-MED", 50.0, -1.25),
                neraca("P", "BRS-MED", -10.0, 2.0),
            ],
            sumber_neraca: vec!["DEMO".into()],
            proyeksi: Vec::new(),
            harga_aktual: Vec::new(),
            kartu: Vec::new(),
            stok_cs: Vec::new(),
        }
    }

    fn cari<'a>(h: &'a HasilPemerataan, kab: &str) -> &'a WilayahHasil {
        h.wilayah.iter().find(|w| w.kode == kab).unwrap()
    }

    #[test]
    fn defisit_dipasangkan_ke_surplus_tercepat_sesuai_kapasitas() {
        let h = analisis(&contoh(), &Parameter::default()).unwrap();
        let vol = |a: &str, b: &str| {
            h.aliran
                .iter()
                .filter(|x| x.asal_kode == a && x.tujuan_kode == b)
                .map(|x| x.volume_ton)
                .sum::<f64>()
        };
        // D takes all of S1 (1 h) and the rest from S2; P is served by S2 over the ferry.
        assert_eq!(
            (vol("S1", "D"), vol("S2", "D"), vol("S2", "P"), vol("S1", "P")),
            (20.0, 10.0, 10.0, 0.0)
        );
        for asal in ["S1", "S2"] {
            let keluar: f64 = h
                .aliran
                .iter()
                .filter(|x| x.asal_kode == asal)
                .map(|x| x.volume_ton)
                .sum();
            let kapasitas = contoh()
                .neraca
                .iter()
                .find(|n| n.kabupaten_kode == asal)
                .unwrap()
                .ton;
            assert!(keluar <= kapasitas + 1e-9);
        }
        let ke_p = h.aliran.iter().find(|x| x.tujuan_kode == "P").unwrap();
        assert_eq!(
            (ke_p.moda, ke_p.jalur.clone(), ke_p.jam_tempuh, ke_p.jarak_km),
            (Moda::Laut, vec!["S2".into(), "P".into()], 5.0, 60.0)
        );
        // Centre of S2, the port, centre of P.
        assert_eq!(
            ke_p.koordinat,
            vec![[96.0 + 2.0, 4.0], [95.0, 5.0], [96.0 + 1.0, 4.0]]
        );
        assert_eq!(ke_p.biaya_rp, (10.0 * 60.0 * TARIF_BAWAAN_TON_KM) as i64);
        assert_eq!(h.ringkasan.total_volume_ton, 40.0);
        assert_eq!(h.ringkasan.belum_terpenuhi_ton, 0.0);
    }

    #[test]
    fn dampak_dijumlahkan_dari_kab_ke_provinsi_dan_nasional() {
        let h = analisis(&contoh(), &Parameter::default()).unwrap();
        // Fully covered: D drops 3% × 0.8 = 2.4%, P drops 2% × 0.8 = 1.6%; rice weight 0.032.
        let d = h.paket.iter().find(|p| p.kabupaten_kode == "D").unwrap();
        assert_eq!(d.estimasi.penurunan_harga_pct, 2.4);
        assert_eq!((d.tekanan_pct, d.tekanan_neraca_pct), (3.0, 3.0));
        assert_eq!(d.estimasi.penurunan_inflasi_kab_pp, 0.0768);
        let p = h.paket.iter().find(|p| p.kabupaten_kode == "P").unwrap();
        assert_eq!(p.estimasi.penurunan_inflasi_kab_pp, 0.0512);
        // Province = 0.0768 × 200/500 + 0.0512 × 100/500 = 0.03072 + 0.01024 = 0.04096.
        assert_eq!(h.dampak.provinsi_pp, 0.041);
        // Nation = 0.04096 × 500/50 000 × 100 = 0.04096 bps.
        assert_eq!(h.dampak.nasional_bps, 0.041);
        let per: Vec<f64> = h
            .dampak
            .per_kabupaten
            .iter()
            .map(|x| x.penurunan_inflasi_pp)
            .collect();
        assert_eq!(per, vec![0.0, 0.0768, 0.0, 0.0512]);
        // D is the more urgent package (3% × weight against 2%).
        assert_eq!(
            (h.paket[0].kabupaten_kode.as_str(), h.paket[0].prioritas),
            ("D", 1)
        );
        assert!(h.asumsi.iter().any(|a| a.contains("BOBOT_IHK_KOMODITAS_ASUMSI")));
        assert!(h.asumsi.iter().any(|a| a.contains("DEMO")));
    }

    #[test]
    fn efektivitas_dan_cakupan_parsial_menurunkan_estimasi() {
        let mut input = contoh();
        // S2 shrinks to 5 t: D gets 20 + 5 = 25 of 30, P nothing → operasi pasar for the rest.
        input.neraca[2].ton = 5.0;
        let p = Parameter {
            efektivitas: 0.5,
            ..Parameter::default()
        };
        let h = analisis(&input, &p).unwrap();
        let d = h.paket.iter().find(|x| x.kabupaten_kode == "D").unwrap();
        // 3% × 25/30 × 0.5 = 1.25%.
        assert_eq!(d.estimasi.penurunan_harga_pct, 1.25);
        let op = d
            .langkah
            .iter()
            .find(|l| l.jenis == JenisLangkah::OperasiPasar)
            .unwrap();
        assert_eq!(op.volume_ton, Some(5.0));
        // 5 t × 1000 kg × Rp 13 900 × 3% = Rp 2 085 000.
        assert_eq!(op.biaya_rp, Some(2_085_000));
        let pp = h.paket.iter().find(|x| x.kabupaten_kode == "P").unwrap();
        assert_eq!(pp.estimasi.penurunan_harga_pct, 0.0);
        assert!(
            pp.langkah
                .iter()
                .any(|l| l.jenis == JenisLangkah::OperasiPasar && l.volume_ton == Some(10.0))
        );
        assert_eq!(h.ringkasan.belum_terpenuhi_ton, 15.0);
    }

    #[test]
    fn gangguan_memindahkan_sumber_pasokan() {
        // D2 sits between S1 (1 h) and S2 (1.5 h) and needs 10 t; both have plenty.
        let mut input = contoh();
        input.wilayah = vec![wil("S1", 100.0), wil("D2", 100.0), wil("S2", 100.0)];
        input.tepi = [
            tepi2("S1", "D2", Moda::Darat, 45.0, 1.0),
            tepi2("D2", "S2", Moda::Darat, 67.5, 1.5),
        ]
        .concat();
        input.neraca = vec![
            neraca("S1", "BRS-MED", 20.0, -0.5),
            neraca("D2", "BRS-MED", -10.0, 1.0),
            neraca("S2", "BRS-MED", 20.0, -0.5),
        ];
        let sumber = |h: &HasilPemerataan| h.aliran.iter().map(|a| a.asal_kode.clone()).collect::<Vec<_>>();
        assert_eq!(
            sumber(&analisis(&input, &Parameter::default()).unwrap()),
            vec!["S1"]
        );
        // A road closure in S1 doubles the S1–D2 time to 2 h: S2 becomes the fastest source.
        input.gangguan = vec![GangguanWilayah {
            kabupaten_kode: "S1".into(),
            tingkat: "TUTUP_TOTAL".into(),
            judul: "Longsor".into(),
        }];
        let h = analisis(&input, &Parameter::default()).unwrap();
        assert_eq!(sumber(&h), vec!["S2"]);
        // The simulated closure of S2 as well puts S1 (2 h) ahead of S2 (3 h) again.
        let p = Parameter {
            gangguan_tambahan: vec!["S2".into()],
            ..Parameter::default()
        };
        let h2 = analisis(&input, &p).unwrap();
        assert_eq!(sumber(&h2), vec!["S1"]);
        assert_eq!(h2.aliran[0].jam_tempuh, 2.0);
        let d2 = h2.paket.iter().find(|x| x.kabupaten_kode == "D2").unwrap();
        assert!(d2.langkah.iter().all(|l| l.jenis != JenisLangkah::Mitigasi));
        let s1 = cari(&h, "S1");
        assert!(s1.penyebab.iter().any(|p| p.kelompok == "LOGISTIK"));
    }

    #[test]
    fn cold_storage_terdekat_menutup_sisa_dan_pulau_dapat_mitigasi() {
        let mut input = contoh();
        input.neraca[2].ton = 0.0; // S2 has nothing to spare.
        input.stok_cs = vec![
            StokCs {
                kode: "CS-JAUH".into(),
                nama: "Gudang S2".into(),
                kabupaten_kode: "S2".into(),
                komoditas_kode: "BRS-MED".into(),
                ton: 100.0,
            },
            StokCs {
                kode: "CS-D".into(),
                nama: "Gudang D".into(),
                kabupaten_kode: "D".into(),
                komoditas_kode: "BRS-MED".into(),
                ton: 4.0,
            },
        ];
        let h = analisis(&input, &Parameter::default()).unwrap();
        let d = h.paket.iter().find(|x| x.kabupaten_kode == "D").unwrap();
        let cs: Vec<(&str, f64)> = d
            .langkah
            .iter()
            .filter(|l| l.jenis == JenisLangkah::ColdStorage)
            .map(|l| (l.asal_kode.as_deref().unwrap(), l.volume_ton.unwrap()))
            .collect();
        // D needs 10 more after S1's 20: 4 t from its own store first, then 6 t from S2's.
        assert_eq!(cs, vec![("D", 4.0), ("S2", 6.0)]);
        assert_eq!(d.estimasi.penurunan_harga_pct, 2.4);
        let p = h.paket.iter().find(|x| x.kabupaten_kode == "P").unwrap();
        assert!(
            p.langkah
                .iter()
                .any(|l| l.jenis == JenisLangkah::Mitigasi && l.judul.contains("kapal"))
        );
        assert_eq!(h.ringkasan.volume_cold_storage_ton, 20.0);
        let wp = cari(&h, "P");
        assert_eq!(wp.tetangga.len(), 1);
        assert_eq!(wp.tetangga[0].jenis, Moda::Laut);
        assert!(wp.penyebab.iter().any(|p| p.kelompok == "LOGISTIK"));
    }

    #[test]
    fn tanpa_neraca_tekanan_dari_harga_dan_tanpa_rencana_ton() {
        let mut input = contoh();
        input.neraca.clear();
        input.sumber_neraca.clear();
        input.harga_aktual = ["S1", "D", "S2", "P"]
            .iter()
            .zip([0.5, 4.0, -0.5, 3.0])
            .map(|(k, v)| PerubahanHarga {
                kabupaten_kode: (*k).into(),
                komoditas_kode: "BRS-MED".into(),
                perubahan_pct: v,
                tanggal: tgl("2026-11-28"),
            })
            .collect();
        let h = analisis(&input, &Parameter::default()).unwrap();
        assert_eq!(h.cakupan_komoditas, vec!["BRS-MED".to_string()]);
        assert!(h.aliran.is_empty());
        assert!(cari(&h, "D").tekanan_pct > cari(&h, "S2").tekanan_pct);
        assert!(h.asumsi.iter().any(|a| a.contains("belum tersedia")));

        let mut p = Parameter::default();
        p.penyesuaian.push(PenyesuaianNeraca {
            kabupaten_kode: "D".into(),
            komoditas_kode: Some("BRS-MED".into()),
            ton: 10.0,
        });
        assert!(matches!(analisis(&input, &p), Err(KernelError::Validation(_))));

        input.harga_aktual.clear();
        let kosong = analisis(&input, &Parameter::default()).unwrap();
        assert!(kosong.cakupan_komoditas.is_empty());
    }

    #[test]
    fn tekanan_berjenjang_dan_metode_inflasi() {
        let mut input = contoh();
        input.proyeksi = vec![
            PerubahanHarga {
                kabupaten_kode: "S1".into(),
                komoditas_kode: "BRS-MED".into(),
                perubahan_pct: 4.0,
                tanggal: tgl("2026-11-25"),
            },
            // Too old: ignored.
            PerubahanHarga {
                kabupaten_kode: "S2".into(),
                komoditas_kode: "BRS-MED".into(),
                perubahan_pct: 9.0,
                tanggal: tgl("2026-10-01"),
            },
        ];
        input.harga_aktual = vec![PerubahanHarga {
            kabupaten_kode: "S2".into(),
            komoditas_kode: "BRS-MED".into(),
            perubahan_pct: 1.5,
            tanggal: tgl("2026-11-29"),
        }];
        input.wilayah[1].inflasi_resmi = Some(InflasiResmi {
            periode: tgl("2026-11-01"),
            mtm: 0.42,
            yoy: Some(2.1),
        });
        let h = analisis(&input, &Parameter::default()).unwrap();
        let s1 = cari(&h, "S1");
        assert_eq!(
            (s1.tekanan_pct, s1.rincian_tekanan[0].sumber),
            (4.0, SumberTekanan::ProyeksiMl)
        );
        // Proxy inflation = 4% × 0.032 = 0.128 pp.
        assert_eq!(
            (s1.inflasi_mtm_pct, s1.metode_inflasi),
            (0.128, MetodeInflasi::ProksiHargaPangan)
        );
        let s2 = cari(&h, "S2");
        assert_eq!(
            (s2.tekanan_pct, s2.rincian_tekanan[0].sumber),
            (1.5, SumberTekanan::HargaAktual)
        );
        let d = cari(&h, "D");
        assert_eq!(
            (d.tekanan_pct, d.rincian_tekanan[0].sumber),
            (3.0, SumberTekanan::Neraca)
        );
        assert_eq!(
            (d.inflasi_mtm_pct, d.inflasi_yoy_pct, d.metode_inflasi),
            (0.42, Some(2.1), MetodeInflasi::BpsResmi)
        );
        // S1 is surplus but its forecast rises 4%: it gets a market package without volume.
        let pk = h.paket.iter().find(|x| x.kabupaten_kode == "S1").unwrap();
        assert!(
            pk.langkah
                .iter()
                .any(|l| l.jenis == JenisLangkah::OperasiPasar && l.volume_ton.is_none())
        );
        assert_eq!(pk.estimasi.penurunan_harga_pct, 0.0);
        assert!(h.asumsi.iter().all(|a| !a.contains("lebih tua")));
    }

    #[test]
    fn moran_dan_kategori_terisi_untuk_setiap_wilayah() {
        let h = analisis(&contoh(), &Parameter::default()).unwrap();
        assert_eq!(h.wilayah.len(), 4);
        // Pressure 3 (D) against −0.5, −1.25 and 2: D is the hot spot.
        let d = cari(&h, "D");
        assert_eq!(d.kategori, KategoriSpasial::Epicenter);
        assert_eq!(cari(&h, "S2").kategori, KategoriSpasial::PenyanggaSurplus);
        assert!(h.moran_global.p_kira >= 0.0 && h.moran_global.p_kira <= 1.0);
        let jumlah: f64 = d.tetangga.iter().map(|t| t.bobot).sum();
        assert!((jumlah - 1.0).abs() < 0.01);
        // D's neighbours: S1 (−0.5, w = 2/3) and S2 (−1.25, w = 1/3) → −0.75.
        assert_eq!(d.skor_rambatan, -0.75);
        assert_eq!(cari(&h, "S1").kategori, KategoriSpasial::PenyanggaSurplus);
        assert_eq!(cari(&h, "P").kategori, KategoriSpasial::Epicenter);
        assert!(d.skor_risiko > cari(&h, "S2").skor_risiko);
        assert_eq!(d.komoditas_pemicu, vec!["BRS-MED".to_string()]);
        assert_eq!(d.penyebab[0].kelompok, "NERACA");
        let v = serde_json::to_value(&h).unwrap();
        assert!(v.get("skenario").is_none());
        assert_eq!(v["wilayah"][1]["kategori"], "EPICENTER");
        assert_eq!(v["paket"][0]["langkah"][0]["jenis"], "REDISTRIBUSI");
    }

    #[test]
    fn penyesuaian_skenario_divalidasi_dan_mengubah_neraca() {
        let input = contoh();
        let u = |kab: &str, ton: f64| PenyesuaianNeraca {
            kabupaten_kode: kab.into(),
            komoditas_kode: Some("BRS-MED".into()),
            ton,
        };
        // S1 loses its surplus: D now takes 30 from S2, and P gets the last 10 of S2.
        let p = Parameter {
            penyesuaian: vec![u("S1", -20.0)],
            ..Parameter::default()
        };
        let h = analisis(&input, &p).unwrap();
        assert!(h.aliran.iter().all(|a| a.asal_kode == "S2"));
        assert_eq!(h.ringkasan.total_volume_ton, 40.0);
        // A bigger deficit in D scales its price pressure with the tonnes: 3% × 40/30 = 4%.
        let p = Parameter {
            penyesuaian: vec![u("D", -10.0)],
            ..Parameter::default()
        };
        let h = analisis(&input, &p).unwrap();
        assert_eq!(cari(&h, "D").tekanan_pct, 4.0);
        assert!(h.asumsi.iter().any(|a| a.contains("diskalakan")));

        let gagal = |p: Parameter| analisis(&input, &p).unwrap_err();
        assert!(matches!(
            gagal(Parameter {
                penyesuaian: vec![u("XX", 1.0)],
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                penyesuaian: vec![u("D", 1.0), u("D", 2.0)],
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                penyesuaian: vec![u("D", f64::NAN)],
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        let tanpa_kom = PenyesuaianNeraca {
            kabupaten_kode: "D".into(),
            komoditas_kode: None,
            ton: 1.0,
        };
        assert!(matches!(
            gagal(Parameter {
                penyesuaian: vec![tanpa_kom],
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                efektivitas: 1.5,
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                efektivitas: f64::NAN,
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                maks_jam: 300.0,
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                gangguan_tambahan: vec!["ZZ".into()],
                ..Parameter::default()
            }),
            KernelError::Validation(_)
        ));
        assert!(matches!(
            gagal(Parameter {
                komoditas: Some("TMT".into()),
                ..Parameter::default()
            }),
            KernelError::NotFound(_)
        ));
    }

    #[test]
    fn batas_jam_membuat_pulau_tak_terjangkau() {
        let p = Parameter {
            maks_jam: 4.0,
            ..Parameter::default()
        };
        let h = analisis(&contoh(), &p).unwrap();
        assert!(
            h.aliran
                .iter()
                .all(|a| a.tujuan_kode != "P" && a.jam_tempuh <= 4.0)
        );
        let pk = h.paket.iter().find(|x| x.kabupaten_kode == "P").unwrap();
        assert!(pk.langkah.iter().any(|l| l.judul.contains("luar daerah")));
        assert_eq!(pk.estimasi.penurunan_harga_pct, 0.0);
    }

    #[test]
    fn data_kosong_tetap_menjawab_semua_wilayah() {
        let mut input = contoh();
        input.neraca.clear();
        input.sumber_neraca.clear();
        let h = analisis(&input, &Parameter::default()).unwrap();
        assert_eq!(h.wilayah.len(), 4);
        assert!(!h.neraca_tersedia, "tanpa neraca, status seimbang bukan hasil ukur");
        assert!(h.aliran.is_empty() && h.paket.is_empty());
        assert_eq!((h.dampak.provinsi_pp, h.moran_global.p_kira), (0.0, 1.0));
        assert!(
            h.wilayah
                .iter()
                .all(|w| w.status_neraca == StatusNeraca::Seimbang && w.kategori == KategoriSpasial::Netral)
        );
    }

    #[test]
    fn format_angka_indonesia() {
        assert_eq!(ribuan(1_234_567), "1.234.567");
        assert_eq!(ribuan(-1000), "-1.000");
        assert_eq!(ribuan(999), "999");
        assert_eq!(desimal(12.345, 1), "12,3");
        assert_eq!(bobot_ihk("BRS-MED"), 0.032);
        assert_eq!(bobot_ihk("ZZZ"), BOBOT_IHK_LAINNYA_ASUMSI);
        assert_eq!(StatusNeraca::dari_ton(0.4), StatusNeraca::Seimbang);
    }
}
