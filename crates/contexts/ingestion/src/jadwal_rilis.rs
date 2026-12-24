//! Release schedule and validity of crawled data: until when the stored period is current, when the source should
//! publish the next one, and whether it must be pulled again now.
//!
//! Pure: the caller passes the newest period it holds, what `crawl_runs` say about the dataset and today's date in
//! Western Indonesia (WIB). Release dates are conservative estimates of the publishers' calendars (BPS publishes the
//! inflation of month M around the 5th of M+1, PDRB of year Y around 31 August Y+1, …); a source that is late is
//! reported as `MENUNGGU_SUMBER`, never as an error of ours.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, Duration, FixedOffset, Months, NaiveDate, Utc};
use serde::Serialize;

/// Validity of one dataset or indicator, in the order the status is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatusJadwal {
    /// The newest run was skipped on purpose (`DILEWATI:`: no key, no variable id, robots.txt).
    TidakAktif,
    /// No run has stored data yet.
    BelumAdaData,
    /// The newest run failed.
    Gagal,
    /// The newest successful pull is older than the dataset's SLA.
    Kedaluwarsa,
    /// The next period should be out and nothing was pulled since.
    JatuhTempo,
    /// The next period should be out, it was pulled since, and the source does not have it yet.
    MenungguSumber,
    /// The stored period is the current one.
    Valid,
}

impl StatusJadwal {
    pub const SEMUA: [Self; 7] = [
        Self::Valid,
        Self::MenungguSumber,
        Self::JatuhTempo,
        Self::Kedaluwarsa,
        Self::Gagal,
        Self::TidakAktif,
        Self::BelumAdaData,
    ];

    pub const fn kode(self) -> &'static str {
        match self {
            Self::TidakAktif => "TIDAK_AKTIF",
            Self::BelumAdaData => "BELUM_ADA_DATA",
            Self::Gagal => "GAGAL",
            Self::Kedaluwarsa => "KEDALUWARSA",
            Self::JatuhTempo => "JATUH_TEMPO",
            Self::MenungguSumber => "MENUNGGU_SUMBER",
            Self::Valid => "VALID",
        }
    }

    pub fn dari_kode(kode: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|s| s.kode().eq_ignore_ascii_case(kode.trim()))
    }

    /// Rank in a list: what needs a pull comes first, what is deliberately off comes last.
    pub const fn peringkat(self) -> u8 {
        match self {
            Self::Gagal => 0,
            Self::Kedaluwarsa => 1,
            Self::JatuhTempo => 2,
            Self::BelumAdaData => 3,
            Self::MenungguSumber => 4,
            Self::Valid => 5,
            Self::TidakAktif => 6,
        }
    }
}

/// Frequency of a dataset or indicator (`indikator_makro.frekuensi`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Frekuensi {
    Harian,
    Bulanan,
    Triwulanan,
    Tahunan,
}

impl Frekuensi {
    pub const fn kode(self) -> &'static str {
        match self {
            Self::Harian => "HARIAN",
            Self::Bulanan => "BULANAN",
            Self::Triwulanan => "TRIWULANAN",
            Self::Tahunan => "TAHUNAN",
        }
    }

    /// `HARIAN`, `BULANAN`, `TRIWULANAN` (or the crawler's `TRIWULAN`), `TAHUNAN`.
    pub fn dari_kode(kode: &str) -> Option<Self> {
        match kode.trim().to_ascii_uppercase().as_str() {
            "HARIAN" => Some(Self::Harian),
            "BULANAN" => Some(Self::Bulanan),
            "TRIWULAN" | "TRIWULANAN" => Some(Self::Triwulanan),
            "TAHUNAN" => Some(Self::Tahunan),
            _ => None,
        }
    }
}

/// What `crawl_runs` say about one `(sumber, dataset)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FaktaTarik {
    /// End (or start) of the newest run, backfills only when there is nothing else.
    pub tarik_terakhir: Option<DateTime<Utc>>,
    pub status_tarik_terakhir: Option<String>,
    pub pesan_terakhir: Option<String>,
    /// Newest run that reached the source: `FRESH` or `SKIPPED_DUPLICATE`.
    pub tarik_berhasil_terakhir: Option<DateTime<Utc>>,
    /// Message of the newest `FRESH` run (it names indicators skipped on purpose).
    pub pesan_segar_terakhir: Option<String>,
    /// Runs that ended in `ERROR`.
    pub jumlah_gagal: i64,
}

/// One schedule to compute.
#[derive(Debug, Clone, Copy)]
pub struct MasukanJadwal<'a> {
    pub sumber: &'a str,
    pub dataset: &'a str,
    /// Indicator key (`ntp`, `<slug>:<seri>`); `None` for a whole dataset.
    pub kunci: Option<&'a str>,
    pub frekuensi: Frekuensi,
    /// Newest stored period (first day of the period; the forecast day for BMKG).
    pub periode_terakhir: Option<NaiveDate>,
    pub fakta: &'a FaktaTarik,
    pub sla_hari: i64,
    /// Today in WIB.
    pub hari_ini: NaiveDate,
}

/// Schedule and validity of one dataset or indicator (`Jadwal` of the API contract).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Jadwal {
    pub status: StatusJadwal,
    pub wajib_tarik: bool,
    pub periode_terakhir: Option<NaiveDate>,
    pub tarik_terakhir: Option<DateTime<Utc>>,
    pub status_tarik_terakhir: Option<String>,
    pub tarik_berhasil_terakhir: Option<DateTime<Utc>>,
    pub periode_berikutnya: Option<NaiveDate>,
    pub perkiraan_rilis_berikutnya: Option<NaiveDate>,
    pub berlaku_sampai: Option<NaiveDate>,
    pub tarik_ulang_pada: Option<NaiveDate>,
    pub jadwal_rilis: String,
    pub rekomendasi: String,
    pub sla_hari: i64,
}

/// How a source publishes the period after the one we hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Aturan {
    /// Month M on day `.0` of month M+1 (BPS monthly releases).
    BulananTanggal(u32),
    /// Year Y on (Y + `tahun`, `bulan`, `hari`).
    TahunanTanggal { tahun: i32, bulan: u32, hari: u32 },
    /// Sakernas wages: February on 15 May, August on 15 November of the same year.
    UpahSakernas,
    /// `.0` days after the last day of the period (defaults per frequency).
    SesudahAkhir(i64),
    /// Day D on D + `.0` days.
    Harian(i64),
    /// BMKG forecast: valid until its last forecast day, which is also when the next one is due.
    Prakiraan,
    /// Field entries: no publisher calendar, only the age of the newest entry.
    TakTerjadwal,
}

#[derive(Debug, Clone, Copy)]
struct AturanRilis {
    aturan: Aturan,
    teks: &'static str,
    /// The indicator is left out of the crawl on purpose (`BPS_VARIABEL_JSON` value `-`).
    dilewati: bool,
}

const fn rilis(aturan: Aturan, teks: &'static str) -> AturanRilis {
    AturanRilis { aturan, teks, dilewati: false }
}

/// Days after the end of a month until most regions have reported its budget realisation to DJPK. ML waits as long
/// before it reads the figure (`ml_domain::indicators`).
pub const HARI_RILIS_APBD: i64 = 60;

const BULANAN_BPS: AturanRilis = rilis(Aturan::BulananTanggal(5), "Bulanan, sekitar tanggal 5 bulan berikutnya");

/// Release calendar of one BPS WebAPI indicator key.
fn aturan_bps(kunci: &str) -> Option<AturanRilis> {
    let tahunan = |tahun, bulan, hari| Aturan::TahunanTanggal { tahun, bulan, hari };
    Some(match kunci {
        "inflasi_mtm" | "inflasi_yoy" | "inflasi_ytd" | "ihk" | "ihk_150" | "ntp" | "inflasi_mtm_kota" => BULANAN_BPS,
        "inflasi_tahunan_kota" => rilis(tahunan(1, 1, 5), "Tahunan, sekitar 5 Januari tahun berikutnya"),
        "produksi_padi" => rilis(tahunan(1, 3, 31), "Tahunan, angka tetap sekitar 31 Maret tahun berikutnya"),
        "upah_buruh" => rilis(
            Aturan::UpahSakernas,
            "Dua kali setahun (Sakernas): periode Februari terbit sekitar 15 Mei, Agustus sekitar 15 November",
        ),
        "tpt" | "tpak" => rilis(tahunan(1, 1, 15), "Tahunan, sekitar 15 Januari tahun berikutnya"),
        "pdrb_adhb" | "pdrb_adhk" | "pertumbuhan_ekonomi" => {
            rilis(tahunan(1, 8, 31), "Tahunan, sekitar 31 Agustus tahun berikutnya")
        }
        "pengeluaran_per_kapita" => rilis(tahunan(0, 12, 15), "Tahunan, sekitar 15 Desember tahun yang sama"),
        "pengeluaran_makanan" => AturanRilis {
            aturan: Aturan::SesudahAkhir(180),
            teks: "Tidak ditarik (variabel BPS sengaja dilewati)",
            dilewati: true,
        },
        "produksi_kayu" => rilis(tahunan(1, 7, 31), "Tahunan, sekitar 31 Juli tahun berikutnya"),
        "produksi_perikanan" => rilis(tahunan(2, 6, 30), "Tahunan, sekitar 30 Juni dua tahun kemudian"),
        _ => return None,
    })
}

/// Expected release day of the period starting at `periode` of a BPS WebAPI key; `None` for a key without its own
/// calendar or one that is skipped on purpose. ML keeps a copy of these dates (`ml_domain::indicators::
/// bps_release_date`, it may not depend on this crate); `tests/rilis_paritas_ml.rs` keeps both equal.
pub fn tanggal_rilis_bps(kunci: &str, frekuensi: Frekuensi, periode: NaiveDate) -> Option<NaiveDate> {
    let aturan = aturan_bps(kunci).filter(|a| !a.dilewati)?;
    perkiraan_rilis(periode, periode, frekuensi, aturan.aturan)
}

/// Default calendar of a frequency.
const fn aturan_bawaan(frekuensi: Frekuensi) -> AturanRilis {
    match frekuensi {
        Frekuensi::Harian => rilis(Aturan::Harian(2), "Harian, sekitar 2 hari setelah tanggal data"),
        Frekuensi::Bulanan => rilis(Aturan::SesudahAkhir(35), "Bulanan, sekitar 35 hari setelah akhir bulan"),
        Frekuensi::Triwulanan => {
            rilis(Aturan::SesudahAkhir(45), "Triwulanan, sekitar 45 hari setelah akhir triwulan")
        }
        Frekuensi::Tahunan => rilis(Aturan::SesudahAkhir(180), "Tahunan, sekitar 180 hari setelah akhir tahun"),
    }
}

/// Slug of a BPS web table dataset (`bps_tbl_01_ihk_01_makanan` -> `ihk_01_makanan`).
fn slug_tabel(dataset: &str) -> Option<&str> {
    let rest = dataset.strip_prefix("bps_tbl_")?;
    let (nomor, slug) = rest.split_once('_')?;
    nomor.bytes().all(|b| b.is_ascii_digit()).then_some(slug)
}

fn aturan_untuk(sumber: &str, dataset: &str, kunci: Option<&str>, frekuensi: Frekuensi) -> AturanRilis {
    let khusus = match sumber {
        "BPS" => kunci.or_else(|| info_bawaan(sumber, dataset).and_then(|d| d.kunci_utama)).and_then(aturan_bps),
        "BPS_TABLES" => slug_tabel(dataset)
            .filter(|s| frekuensi == Frekuensi::Bulanan && (s.starts_with("ihk") || s.starts_with("inflasi")))
            .map(|_| BULANAN_BPS),
        "PIHPS" => Some(rilis(Aturan::Harian(1), "Harian, harga hari kerja terbit H+1")),
        "OPEN_METEO" => Some(rilis(Aturan::Harian(5), "Harian, arsip tersedia sekitar 5 hari setelah tanggal data")),
        "BMKG" => Some(rilis(
            Aturan::Prakiraan,
            "Harian, prakiraan beberapa hari ke depan; berlaku sampai tanggal prakiraan terakhir",
        )),
        "LAPANGAN" => Some(rilis(
            Aturan::TakTerjadwal,
            "Tidak terjadwal (entri petugas lapangan); dinilai dari umur data",
        )),
        "DJPK" => Some(rilis(
            Aturan::SesudahAkhir(HARI_RILIS_APBD),
            "Bulanan (realisasi APBD), sekitar 60 hari setelah akhir bulan",
        )),
        _ => None,
    };
    khusus.unwrap_or(aturan_bawaan(frekuensi))
}

/// What the API knows of a dataset of the crawler without asking it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoDataset {
    pub nama: &'static str,
    pub frekuensi: Frekuensi,
    /// Days after which a dataset without a successful pull is stale (`DatasetDefinition::stale_sla_days`).
    pub sla_hari: i64,
    /// BPS WebAPI key whose calendar stands for the dataset while none of its indicators has data.
    pub kunci_utama: Option<&'static str>,
}

const fn info(
    nama: &'static str,
    frekuensi: Frekuensi,
    sla_hari: i64,
    kunci_utama: Option<&'static str>,
) -> InfoDataset {
    InfoDataset { nama, frekuensi, sla_hari, kunci_utama }
}

/// Datasets of the crawler and their stale SLA, as `crates/crawler-core/src/config/source_specs.rs` defines them
/// (a crawler test checks both agree).
const DATASET: &[(&str, &str, InfoDataset)] = &[
    ("PIHPS", "pihps_harga_pangan_harian", info("Harga pangan harian (PIHPS Bank Indonesia)", Frekuensi::Harian, 2, None)),
    ("BAPANAS", "bapanas_panel_harga", info("Panel harga pangan (Bapanas)", Frekuensi::Harian, 2, None)),
    ("SP2KP", "sp2kp_kemendag_harian", info("Harga pangan harian (SP2KP Kemendag)", Frekuensi::Harian, 2, None)),
    (
        "SP2KP",
        "sp2kp_peta_provinsi",
        info("Peta harga provinsi & nasional (SP2KP Kemendag)", Frekuensi::Harian, 2, None),
    ),
    ("SP2KP", "sp2kp_het_ha_aceh", info("Harga vs HET/HA Aceh (SP2KP Kemendag)", Frekuensi::Harian, 2, None)),
    (
        "SP2KP",
        "sp2kp_harga_pasar_aceh",
        info("Harga per pasar Aceh (Statistik SP2KP Kemendag)", Frekuensi::Harian, 2, None),
    ),
    (
        "SP2KP",
        "sp2kp_harga_variant_aceh",
        info("Harga semua varian per kab/kota Aceh (Statistik SP2KP Kemendag)", Frekuensi::Harian, 2, None),
    ),
    (
        "SP2KP",
        "sp2kp_tabulasi_harga_aceh",
        info("Tabulasi harga & HET/HA Aceh (Statistik SP2KP Kemendag)", Frekuensi::Harian, 2, None),
    ),
    ("BMKG", "prakiraan_cuaca_adm4", info("Prakiraan cuaca (BMKG)", Frekuensi::Harian, 1, None)),
    ("BMKG", "peringatan_dini_cuaca", info("Peringatan dini cuaca (BMKG)", Frekuensi::Harian, 1, None)),
    ("OPEN_METEO", "arsip_iklim_harian", info("Arsip iklim harian (Open-Meteo)", Frekuensi::Harian, 7, None)),
    ("DJPK", "apbd_pemda", info("APBD pemerintah daerah (DJPK Kemenkeu)", Frekuensi::Bulanan, 90, None)),
    ("LAPANGAN", "entri_harga", info("Entri harga petugas lapangan", Frekuensi::Harian, 1, None)),
    ("BPS", "ihk_150_kabkota", info("IHK 150 kab/kota (BPS WebAPI)", Frekuensi::Bulanan, 35, Some("ihk_150"))),
    (
        "BPS",
        "bps_inflasi_kota",
        info("Inflasi bulanan kota inflasi Aceh (BPS WebAPI)", Frekuensi::Bulanan, 35, Some("inflasi_mtm_kota")),
    ),
    ("BPS", "bps_inflasi", info("Inflasi & IHK (BPS WebAPI)", Frekuensi::Bulanan, 35, Some("inflasi_mtm"))),
    (
        "BPS",
        "bps_konsumsi_pendapatan",
        info("Konsumsi & pengeluaran (BPS WebAPI)", Frekuensi::Tahunan, 190, Some("pengeluaran_per_kapita")),
    ),
    ("BPS", "bps_neraca", info("PDRB & pertumbuhan ekonomi (BPS WebAPI)", Frekuensi::Tahunan, 100, Some("pdrb_adhk"))),
    (
        "BPS",
        "bps_tenaga_kerja",
        info("Ketenagakerjaan & upah (BPS WebAPI)", Frekuensi::Bulanan, 190, Some("upah_buruh")),
    ),
    ("BPS", "bps_pertanian", info("NTP & produksi padi (BPS WebAPI)", Frekuensi::Bulanan, 35, Some("ntp"))),
    ("BPS", "bps_kehutanan", info("Produksi kayu (BPS WebAPI)", Frekuensi::Tahunan, 370, Some("produksi_kayu"))),
    (
        "BPS",
        "bps_perikanan",
        info("Perikanan tangkap laut (BPS WebAPI)", Frekuensi::Tahunan, 370, Some("produksi_perikanan")),
    ),
];

fn info_bawaan(sumber: &str, dataset: &str) -> Option<InfoDataset> {
    DATASET.iter().find(|(s, d, _)| *s == sumber && *d == dataset).map(|(_, _, i)| *i)
}

/// Name, frequency and SLA of a dataset. A BPS web table is monthly when it is an index or inflation table and
/// annual otherwise; a dataset the table does not know is treated as daily with a three-day SLA.
pub fn info_dataset(sumber: &str, dataset: &str) -> InfoDataset {
    if let Some(i) = info_bawaan(sumber, dataset) {
        return i;
    }
    if sumber == "BPS_TABLES" {
        let bulanan = slug_tabel(dataset).is_some_and(|s| s.starts_with("ihk") || s.starts_with("inflasi"));
        let frekuensi = if bulanan { Frekuensi::Bulanan } else { Frekuensi::Tahunan };
        return info("Tabel statistik BPS", frekuensi, 35, None);
    }
    info("", Frekuensi::Harian, 3, None)
}

/// Today's date in Western Indonesia (UTC+7), the zone of every date of the schedule.
pub fn hari_ini_wib(sekarang: DateTime<Utc>) -> NaiveDate {
    tanggal_wib(sekarang)
}

/// Date of an instant in WIB.
pub fn tanggal_wib(t: DateTime<Utc>) -> NaiveDate {
    match FixedOffset::east_opt(7 * 3600) {
        Some(zona) => t.with_timezone(&zona).date_naive(),
        None => t.date_naive(),
    }
}

const BULAN_PANJANG: [&str; 12] = [
    "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November",
    "Desember",
];
const BULAN_PENDEK: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];

/// `2026-12-05` -> `5 Des 2026`.
pub fn tanggal_id(d: NaiveDate) -> String {
    format!("{} {} {}", d.day(), BULAN_PENDEK.get(d.month0() as usize).copied().unwrap_or(""), d.year())
}

/// Period as a reader says it: `22 Des 2026`, `November 2026`, `Triwulan IV 2026`, `tahun 2025`.
pub fn label_periode(periode: NaiveDate, frekuensi: Frekuensi) -> String {
    match frekuensi {
        Frekuensi::Harian => tanggal_id(periode),
        Frekuensi::Bulanan => {
            format!("{} {}", BULAN_PANJANG.get(periode.month0() as usize).copied().unwrap_or(""), periode.year())
        }
        Frekuensi::Triwulanan => {
            let romawi = ["I", "II", "III", "IV"].get((periode.month0() / 3) as usize).copied().unwrap_or("");
            format!("Triwulan {romawi} {}", periode.year())
        }
        Frekuensi::Tahunan => format!("tahun {}", periode.year()),
    }
}

fn awal_bulan(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

fn tambah_bulan(d: NaiveDate, n: u32) -> Option<NaiveDate> {
    d.checked_add_months(Months::new(n))
}

fn awal_triwulan(d: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(d.year(), d.month0() / 3 * 3 + 1, 1).unwrap_or(d)
}

/// Last day of the period that starts on (or contains) `d`.
fn akhir_periode(d: NaiveDate, frekuensi: Frekuensi) -> Option<NaiveDate> {
    let sesudah = match frekuensi {
        Frekuensi::Harian => return Some(d),
        Frekuensi::Bulanan => tambah_bulan(awal_bulan(d), 1)?,
        Frekuensi::Triwulanan => tambah_bulan(awal_triwulan(d), 3)?,
        Frekuensi::Tahunan => NaiveDate::from_ymd_opt(d.year() + 1, 1, 1)?,
    };
    sesudah.pred_opt()
}

fn periode_berikutnya(p: NaiveDate, frekuensi: Frekuensi, aturan: Aturan) -> Option<NaiveDate> {
    match aturan {
        Aturan::UpahSakernas => {
            let (tahun, bulan) = match p.month() {
                1 => (p.year(), 2),
                2..=7 => (p.year(), 8),
                _ => (p.year() + 1, 2),
            };
            NaiveDate::from_ymd_opt(tahun, bulan, 1)
        }
        Aturan::Harian(_) | Aturan::Prakiraan | Aturan::TakTerjadwal => p.succ_opt(),
        Aturan::BulananTanggal(_) | Aturan::TahunanTanggal { .. } | Aturan::SesudahAkhir(_) => match frekuensi {
            Frekuensi::Harian => p.succ_opt(),
            Frekuensi::Bulanan => tambah_bulan(awal_bulan(p), 1),
            Frekuensi::Triwulanan => tambah_bulan(awal_triwulan(p), 3),
            Frekuensi::Tahunan => NaiveDate::from_ymd_opt(p.year() + 1, 1, 1),
        },
    }
}

/// Expected release of period `n` (the one after `p`).
fn perkiraan_rilis(n: NaiveDate, p: NaiveDate, frekuensi: Frekuensi, aturan: Aturan) -> Option<NaiveDate> {
    match aturan {
        Aturan::BulananTanggal(hari) => tambah_bulan(awal_bulan(n), 1)?.with_day(hari),
        Aturan::TahunanTanggal { tahun, bulan, hari } => NaiveDate::from_ymd_opt(n.year() + tahun, bulan, hari),
        Aturan::UpahSakernas => {
            NaiveDate::from_ymd_opt(n.year(), if n.month() <= 2 { 5 } else { 11 }, 15)
        }
        Aturan::SesudahAkhir(hari) => Some(akhir_periode(n, frekuensi)? + Duration::days(hari)),
        Aturan::Harian(hari) => Some(n + Duration::days(hari)),
        Aturan::Prakiraan => Some(p),
        Aturan::TakTerjadwal => None,
    }
}

/// First letter in upper case.
fn kapital(teks: &str) -> String {
    let mut c = teks.chars();
    c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// At most `maks` characters, with `…` when cut.
fn ringkas(teks: &str, maks: usize) -> String {
    let teks = teks.trim();
    if teks.chars().count() <= maks {
        return teks.to_string();
    }
    format!("{}…", teks.chars().take(maks).collect::<String>().trim_end())
}

/// Whether the run was skipped on purpose.
fn run_dilewati(fakta: &FaktaTarik) -> bool {
    fakta.status_tarik_terakhir.as_deref() == Some("SKIPPED")
        || fakta.pesan_terakhir.as_deref().is_some_and(|p| p.trim_start().starts_with("DILEWATI:"))
}

/// Recommendation of a skipped run: its action (`…; tindakan: <action>`), then why.
fn saran_dilewati(pesan: &str) -> String {
    let isi = pesan.trim().strip_prefix("DILEWATI:").unwrap_or(pesan).trim();
    match isi.split_once("; tindakan:") {
        Some((alasan, tindakan)) => format!(
            "{}. Alasan dilewati: {}.",
            kapital(tindakan.trim().trim_end_matches('.')),
            alasan.trim().trim_end_matches('.')
        ),
        None if isi.is_empty() => "Sumber sengaja dilewati crawler; periksa konfigurasinya bila datanya dibutuhkan."
            .into(),
        None => format!("Sumber sengaja dilewati: {}.", isi.trim_end_matches('.')),
    }
}

/// Compute the schedule of one dataset or indicator.
pub fn hitung_jadwal(m: &MasukanJadwal<'_>) -> Jadwal {
    let rilis_ = aturan_untuk(m.sumber, m.dataset, m.kunci, m.frekuensi);
    let aturan = rilis_.aturan;
    let fakta = m.fakta;
    let p = m.periode_terakhir;
    let n = p.and_then(|p| periode_berikutnya(p, m.frekuensi, aturan));
    let perkiraan = match (n, p) {
        (Some(n), Some(p)) => perkiraan_rilis(n, p, m.frekuensi, aturan),
        _ => None,
    };
    let berlaku_sampai = match aturan {
        Aturan::TakTerjadwal => p.map(|p| p + Duration::days(m.sla_hari)),
        _ => perkiraan,
    };
    let berhasil = fakta.tarik_berhasil_terakhir.map(tanggal_wib);
    let besok = m.hari_ini.succ_opt();
    // Daily data is named by its day, Sakernas wages by their survey month.
    let frek_label = match aturan {
        Aturan::Harian(_) | Aturan::Prakiraan | Aturan::TakTerjadwal => Frekuensi::Harian,
        Aturan::UpahSakernas => Frekuensi::Bulanan,
        _ => m.frekuensi,
    };
    let label = |d: NaiveDate| label_periode(d, frek_label);
    let jadi = |status, wajib_tarik, tarik_ulang_pada, rekomendasi: String| Jadwal {
        status,
        wajib_tarik,
        periode_terakhir: p,
        tarik_terakhir: fakta.tarik_terakhir,
        status_tarik_terakhir: fakta.status_tarik_terakhir.clone(),
        tarik_berhasil_terakhir: fakta.tarik_berhasil_terakhir,
        periode_berikutnya: n,
        perkiraan_rilis_berikutnya: perkiraan,
        berlaku_sampai,
        tarik_ulang_pada,
        jadwal_rilis: rilis_.teks.to_string(),
        rekomendasi,
        sla_hari: m.sla_hari,
    };

    // 1. Skipped on purpose: the run, or this one indicator.
    if run_dilewati(fakta) {
        let saran = saran_dilewati(fakta.pesan_terakhir.as_deref().unwrap_or(""));
        return jadi(StatusJadwal::TidakAktif, false, None, saran);
    }
    if p.is_none()
        && let Some(kunci) = m.kunci
    {
        let tanda = format!("{kunci}: sengaja dilewati");
        let disebut = [&fakta.pesan_terakhir, &fakta.pesan_segar_terakhir]
            .into_iter()
            .any(|pesan| pesan.as_deref().is_some_and(|t| t.contains(&tanda)));
        if disebut || rilis_.dilewati {
            return jadi(
                StatusJadwal::TidakAktif,
                false,
                None,
                format!(
                    "Variabel BPS untuk {kunci} sengaja dilewati (BPS_VARIABEL_JSON bernilai \"-\"); isi id \
                     variabelnya bila indikator ini dibutuhkan."
                ),
            );
        }
    }

    // 2. Nothing stored yet.
    let gagal_terakhir = fakta.status_tarik_terakhir.as_deref() == Some("ERROR");
    let Some(p) = p else {
        let wajib = fakta.jumlah_gagal > 0 || gagal_terakhir;
        let saran = if wajib {
            "Belum ada data tersimpan dan tarik sebelumnya gagal; periksa pesan galat lalu tarik ulang.".to_string()
        } else if fakta.tarik_terakhir.is_none() {
            "Belum pernah ditarik; jalankan crawler untuk sumber ini.".to_string()
        } else if aturan == Aturan::TakTerjadwal {
            "Belum ada entri sah; data muncul setelah petugas lapangan mengirim entri harga.".to_string()
        } else {
            "Tarik terakhir belum menghasilkan data; periksa konfigurasi sumber atau tunggu sumber menerbitkan data."
                .to_string()
        };
        return jadi(StatusJadwal::BelumAdaData, wajib, wajib.then_some(m.hari_ini), saran);
    };

    // 3. The newest run failed.
    if gagal_terakhir {
        let kapan = fakta.tarik_terakhir.map(|t| format!(" ({})", tanggal_id(tanggal_wib(t)))).unwrap_or_default();
        let pesan = fakta.pesan_terakhir.as_deref().map(|t| ringkas(t, 140)).filter(|t| !t.is_empty());
        let saran = match pesan {
            Some(pesan) => format!(
                "Tarik terakhir{kapan} gagal: {}. Periksa galatnya lalu tarik ulang hari ini.",
                pesan.trim_end_matches('.')
            ),
            None => format!("Tarik terakhir{kapan} gagal; tarik ulang hari ini."),
        };
        return jadi(StatusJadwal::Gagal, true, Some(m.hari_ini), saran);
    }

    // 4. Too old: the newest successful pull, or for field entries the newest entry.
    let (acuan, umur) = match aturan {
        Aturan::TakTerjadwal => (Some(p), Some((m.hari_ini - p).num_days())),
        _ => (berhasil, berhasil.map(|b| (m.hari_ini - b).num_days())),
    };
    if umur.is_none_or(|u| u > m.sla_hari) {
        let saran = match (acuan, umur) {
            (Some(acuan), Some(umur)) if aturan == Aturan::TakTerjadwal => format!(
                "Entri terakhir {} sudah {umur} hari (batas {} hari); minta petugas lapangan mengirim entri harga.",
                tanggal_id(acuan),
                m.sla_hari
            ),
            (Some(acuan), Some(umur)) => format!(
                "Tarik berhasil terakhir {} sudah {umur} hari lalu (batas {} hari); tarik ulang sekarang.",
                tanggal_id(acuan),
                m.sla_hari
            ),
            _ => "Belum ada tarik berhasil yang tercatat untuk data ini; tarik ulang sekarang untuk memastikan data \
                  masih terkini."
                .to_string(),
        };
        return jadi(StatusJadwal::Kedaluwarsa, true, Some(m.hari_ini), saran);
    }

    // 5./6. The next period should be out.
    if let (Some(n), Some(r)) = (n, perkiraan)
        && m.hari_ini >= r
    {
        // A forecast is renewed every day: once it runs out, only a pull of today counts.
        if aturan == Aturan::Prakiraan {
            return if berhasil.is_some_and(|b| b >= m.hari_ini) {
                let saran = format!(
                    "Prakiraan hanya sampai {} dan sumber belum memperbaruinya; tarik ulang harian sampai muncul.",
                    tanggal_id(p)
                );
                jadi(StatusJadwal::MenungguSumber, false, besok, saran)
            } else {
                let saran = format!("Prakiraan berakhir {}; tarik ulang sekarang.", tanggal_id(p));
                jadi(StatusJadwal::JatuhTempo, true, Some(m.hari_ini), saran)
            };
        }
        if berhasil.is_some_and(|b| b >= r) {
            let saran = format!(
                "Periode {} seharusnya terbit ±{} tetapi belum ada di sumber; tarik ulang harian sampai muncul.",
                label(n),
                tanggal_id(r)
            );
            return jadi(StatusJadwal::MenungguSumber, false, besok, saran);
        }
        let saran = format!(
            "Periode {} diperkirakan terbit ±{} dan belum ditarik sejak itu; tarik ulang sekarang.",
            label(n),
            tanggal_id(r)
        );
        return jadi(StatusJadwal::JatuhTempo, true, Some(m.hari_ini), saran);
    }

    // 7. Current.
    let saran = match (aturan, n, perkiraan, berlaku_sampai) {
        (Aturan::Prakiraan, _, _, _) => format!(
            "Prakiraan berlaku sampai {}; crawler harian memperbaruinya sebelum tanggal itu.",
            tanggal_id(p)
        ),
        (Aturan::TakTerjadwal, _, _, Some(b)) => format!(
            "Entri terakhir {} masih dalam batas {} hari (sampai {}).",
            tanggal_id(p),
            m.sla_hari,
            tanggal_id(b)
        ),
        (_, Some(n), Some(r), _) => format!(
            "Data terkini sampai periode {}. Periode {} diperkirakan terbit ±{}; tarik ulang pada tanggal itu.",
            label(p),
            label(n),
            tanggal_id(r)
        ),
        _ => format!("Data terkini sampai periode {}.", label(p)),
    };
    jadi(StatusJadwal::Valid, false, perkiraan.or(berlaku_sampai), saran)
}

/// List order: what must be pulled first, then by status, then the earliest expected release.
pub fn urutan_mendesak(a: &Jadwal, b: &Jadwal) -> Ordering {
    b.wajib_tarik
        .cmp(&a.wajib_tarik)
        .then(a.status.peringkat().cmp(&b.status.peringkat()))
        .then_with(|| match (a.perkiraan_rilis_berikutnya, b.perkiraan_rilis_berikutnya) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
}

/// Index of the schedule that stands for a whole dataset: the most urgent of its indicators with data; only when
/// none has data, the most urgent of all.
pub fn paling_mendesak(jadwal: &[Jadwal]) -> Option<usize> {
    let ada_data = jadwal.iter().any(|j| j.periode_terakhir.is_some());
    jadwal
        .iter()
        .enumerate()
        .filter(|(_, j)| !ada_data || j.periode_terakhir.is_some())
        .min_by(|(_, a), (_, b)| urutan_mendesak(a, b))
        .map(|(i, _)| i)
}

/// Count of schedules per status (`ringkasan` of the API).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct RingkasanJadwal {
    pub valid: u64,
    pub menunggu_sumber: u64,
    pub jatuh_tempo: u64,
    pub kedaluwarsa: u64,
    pub gagal: u64,
    pub tidak_aktif: u64,
    pub belum_ada_data: u64,
    pub wajib_tarik: u64,
}

impl RingkasanJadwal {
    pub fn tambah(&mut self, j: &Jadwal) {
        let hitung = match j.status {
            StatusJadwal::Valid => &mut self.valid,
            StatusJadwal::MenungguSumber => &mut self.menunggu_sumber,
            StatusJadwal::JatuhTempo => &mut self.jatuh_tempo,
            StatusJadwal::Kedaluwarsa => &mut self.kedaluwarsa,
            StatusJadwal::Gagal => &mut self.gagal,
            StatusJadwal::TidakAktif => &mut self.tidak_aktif,
            StatusJadwal::BelumAdaData => &mut self.belum_ada_data,
        };
        *hitung += 1;
        self.wajib_tarik += u64::from(j.wajib_tarik);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, h: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, h).unwrap()
    }

    /// 06:00 WIB of a date, as the daily crawl runs.
    fn pagi(t: NaiveDate) -> DateTime<Utc> {
        t.and_hms_opt(6, 0, 0).unwrap().and_utc() - Duration::hours(7)
    }

    fn fakta(status: &str, tarik: NaiveDate, berhasil: Option<NaiveDate>, pesan: &str) -> FaktaTarik {
        FaktaTarik {
            tarik_terakhir: Some(pagi(tarik)),
            status_tarik_terakhir: Some(status.into()),
            pesan_terakhir: Some(pesan.into()),
            tarik_berhasil_terakhir: berhasil.map(pagi),
            pesan_segar_terakhir: None,
            jumlah_gagal: 0,
        }
    }

    struct Kasus<'a> {
        sumber: &'a str,
        dataset: &'a str,
        kunci: Option<&'a str>,
        frekuensi: Frekuensi,
        sla: i64,
    }

    const NTP: Kasus<'static> =
        Kasus { sumber: "BPS", dataset: "bps_pertanian", kunci: Some("ntp"), frekuensi: Frekuensi::Bulanan, sla: 35 };

    fn jadwal(k: &Kasus<'_>, periode: Option<NaiveDate>, f: &FaktaTarik, hari_ini: NaiveDate) -> Jadwal {
        hitung_jadwal(&MasukanJadwal {
            sumber: k.sumber,
            dataset: k.dataset,
            kunci: k.kunci,
            frekuensi: k.frekuensi,
            periode_terakhir: periode,
            fakta: f,
            sla_hari: k.sla,
            hari_ini,
        })
    }

    #[test]
    fn a_monthly_bps_figure_is_valid_until_the_5th_of_the_month_after_next() {
        let hari = d(2026, 12, 2);
        let j = jadwal(&NTP, Some(d(2026, 10, 1)), &fakta("FRESH", hari, Some(hari), "baru 50"), hari);
        assert_eq!(j.status, StatusJadwal::Valid);
        assert!(!j.wajib_tarik);
        assert_eq!(j.periode_berikutnya, Some(d(2026, 11, 1)));
        assert_eq!(j.perkiraan_rilis_berikutnya, Some(d(2026, 12, 5)));
        assert_eq!(j.berlaku_sampai, Some(d(2026, 12, 5)));
        assert_eq!(j.tarik_ulang_pada, Some(d(2026, 12, 5)));
        assert_eq!(j.jadwal_rilis, "Bulanan, sekitar tanggal 5 bulan berikutnya");
        assert_eq!(
            j.rekomendasi,
            "Data terkini sampai periode Oktober 2026. Periode November 2026 diperkirakan terbit ±5 Des 2026; tarik \
             ulang pada tanggal itu."
        );
        assert_eq!(j.sla_hari, 35);
    }

    #[test]
    fn a_release_that_is_late_at_the_source_waits_and_one_not_pulled_is_due() {
        let hari = d(2026, 12, 22);
        // Pulled this morning, after the expected release: the source does not have November yet.
        let menunggu = jadwal(&NTP, Some(d(2026, 10, 1)), &fakta("SKIPPED_DUPLICATE", hari, Some(hari), ""), hari);
        assert_eq!(menunggu.status, StatusJadwal::MenungguSumber);
        assert!(!menunggu.wajib_tarik);
        assert_eq!(menunggu.tarik_ulang_pada, Some(d(2026, 12, 23)));
        assert_eq!(
            menunggu.rekomendasi,
            "Periode November 2026 seharusnya terbit ±5 Des 2026 tetapi belum ada di sumber; tarik ulang harian \
             sampai muncul."
        );
        // Last pulled before the 5th: due.
        let lalu = d(2026, 12, 4);
        let tempo = jadwal(&NTP, Some(d(2026, 10, 1)), &fakta("FRESH", lalu, Some(lalu), ""), hari);
        assert_eq!(tempo.status, StatusJadwal::JatuhTempo);
        assert!(tempo.wajib_tarik);
        assert_eq!(tempo.tarik_ulang_pada, Some(hari));
        assert!(tempo.rekomendasi.starts_with("Periode November 2026 diperkirakan terbit ±5 Des 2026"), "{}", tempo.rekomendasi);
        // On the release day itself, before the morning crawl.
        let pagi_rilis = jadwal(&NTP, Some(d(2026, 10, 1)), &fakta("FRESH", lalu, Some(lalu), ""), d(2026, 12, 5));
        assert_eq!(pagi_rilis.status, StatusJadwal::JatuhTempo);
    }

    #[test]
    fn december_is_expected_on_the_5th_of_january_of_the_next_year() {
        let hari = d(2027, 1, 2);
        let j = jadwal(&NTP, Some(d(2026, 11, 1)), &fakta("FRESH", hari, Some(hari), ""), hari);
        assert_eq!(j.periode_berikutnya, Some(d(2026, 12, 1)));
        assert_eq!(j.perkiraan_rilis_berikutnya, Some(d(2027, 1, 5)));
        assert_eq!(j.status, StatusJadwal::Valid);
    }

    #[test]
    fn sakernas_wages_alternate_february_and_august() {
        let upah = Kasus { kunci: Some("upah_buruh"), dataset: "bps_tenaga_kerja", sla: 190, ..NTP };
        let hari = d(2026, 6, 1);
        let f = fakta("FRESH", hari, Some(hari), "");
        let feb = jadwal(&upah, Some(d(2026, 2, 1)), &f, hari);
        assert_eq!(feb.periode_berikutnya, Some(d(2026, 8, 1)));
        assert_eq!(feb.perkiraan_rilis_berikutnya, Some(d(2026, 11, 15)));
        assert!(feb.rekomendasi.contains("Periode Agustus 2026 diperkirakan terbit ±15 Nov 2026"), "{}", feb.rekomendasi);
        let agu = jadwal(&upah, Some(d(2025, 8, 1)), &f, hari);
        assert_eq!(agu.periode_berikutnya, Some(d(2026, 2, 1)));
        assert_eq!(agu.perkiraan_rilis_berikutnya, Some(d(2026, 5, 15)));
        assert_eq!(agu.status, StatusJadwal::MenungguSumber);
    }

    #[test]
    fn annual_bps_figures_follow_their_own_lag() {
        let hari = d(2026, 12, 22);
        let f = fakta("SKIPPED_DUPLICATE", hari, Some(hari), "");
        let kasus = |kunci, dataset| Kasus { kunci: Some(kunci), dataset, frekuensi: Frekuensi::Tahunan, sla: 370, ..NTP };
        let cek = |kunci, dataset, periode: NaiveDate, rilis: NaiveDate| {
            let j = jadwal(&kasus(kunci, dataset), Some(periode), &f, hari);
            assert_eq!(j.perkiraan_rilis_berikutnya, Some(rilis), "{kunci}");
            assert_eq!(j.periode_berikutnya, Some(d(periode.year() + 1, 1, 1)), "{kunci}");
            j
        };
        // Fish catch of 2024 is out by mid 2026; 2025 is due 30 June 2027.
        assert_eq!(cek("produksi_perikanan", "bps_perikanan", d(2024, 1, 1), d(2027, 6, 30)).status, StatusJadwal::Valid);
        let padi = cek("produksi_padi", "bps_pertanian", d(2024, 1, 1), d(2026, 3, 31));
        assert_eq!(padi.status, StatusJadwal::MenungguSumber);
        assert!(padi.rekomendasi.starts_with("Periode tahun 2025 seharusnya terbit ±31 Mar 2026"), "{}", padi.rekomendasi);
        cek("pdrb_adhk", "bps_neraca", d(2025, 1, 1), d(2027, 8, 31));
        cek("tpt", "bps_tenaga_kerja", d(2025, 1, 1), d(2027, 1, 15));
        cek("pengeluaran_per_kapita", "bps_konsumsi_pendapatan", d(2025, 1, 1), d(2026, 12, 15));
        cek("produksi_kayu", "bps_kehutanan", d(2024, 1, 1), d(2026, 7, 31));
    }

    #[test]
    fn frequency_defaults_apply_without_a_rule_of_their_own() {
        let hari = d(2026, 12, 22);
        let f = fakta("FRESH", hari, Some(hari), "");
        let kasus = |frekuensi| Kasus { sumber: "LAIN", dataset: "x", kunci: None, frekuensi, sla: 400 };
        let cek = |frekuensi, periode, rilis| {
            assert_eq!(jadwal(&kasus(frekuensi), Some(periode), &f, hari).perkiraan_rilis_berikutnya, Some(rilis));
        };
        cek(Frekuensi::Harian, d(2026, 12, 21), d(2026, 12, 24));
        cek(Frekuensi::Bulanan, d(2026, 11, 1), d(2027, 2, 4));
        cek(Frekuensi::Triwulanan, d(2026, 7, 1), d(2027, 2, 14));
        cek(Frekuensi::Tahunan, d(2025, 1, 1), d(2027, 6, 29));
        // A monthly BPS web table follows the BPS calendar; an annual one the default.
        let tabel = |dataset, frekuensi| Kasus { sumber: "BPS_TABLES", dataset, kunci: Some("x:y"), frekuensi, sla: 35 };
        let ihk = jadwal(&tabel("bps_tbl_01_ihk_01_makanan", Frekuensi::Bulanan), Some(d(2026, 11, 1)), &f, hari);
        assert_eq!(ihk.perkiraan_rilis_berikutnya, Some(d(2027, 1, 5)));
        let konsumsi = jadwal(&tabel("bps_tbl_35_konsumsi_padi_padian", Frekuensi::Tahunan), Some(d(2025, 1, 1)), &f, hari);
        assert_eq!(konsumsi.perkiraan_rilis_berikutnya, Some(d(2027, 6, 29)));
    }

    #[test]
    fn daily_sources_have_their_own_lag_and_a_bmkg_forecast_reaches_into_the_future() {
        let hari = d(2026, 12, 22);
        let f = fakta("FRESH", hari, Some(hari), "");
        let harian = |sumber, dataset, sla| Kasus { sumber, dataset, kunci: None, frekuensi: Frekuensi::Harian, sla };
        let pihps = jadwal(&harian("PIHPS", "pihps_harga_pangan_harian", 2), Some(d(2026, 12, 21)), &f, hari);
        assert_eq!((pihps.status, pihps.perkiraan_rilis_berikutnya), (StatusJadwal::Valid, Some(d(2026, 12, 23))));
        assert!(pihps.rekomendasi.contains("periode 21 Des 2026"), "{}", pihps.rekomendasi);
        let om = jadwal(&harian("OPEN_METEO", "arsip_iklim_harian", 7), Some(d(2026, 12, 20)), &f, hari);
        assert_eq!(om.perkiraan_rilis_berikutnya, Some(d(2026, 12, 26)));

        let bmkg = harian("BMKG", "prakiraan_cuaca_adm4", 1);
        let j = jadwal(&bmkg, Some(d(2026, 12, 24)), &f, hari);
        assert_eq!(j.status, StatusJadwal::Valid);
        assert_eq!((j.berlaku_sampai, j.tarik_ulang_pada), (Some(d(2026, 12, 24)), Some(d(2026, 12, 24))));
        assert_eq!(j.periode_berikutnya, Some(d(2026, 12, 25)));
        // The forecast has run out and was pulled today: the source is late. Not pulled since: due.
        let habis = jadwal(&bmkg, Some(d(2026, 12, 22)), &f, hari);
        assert_eq!(habis.status, StatusJadwal::MenungguSumber);
        let kemarin = d(2026, 12, 21);
        let tempo = jadwal(&bmkg, Some(d(2026, 12, 21)), &fakta("FRESH", kemarin, Some(kemarin), ""), hari);
        assert_eq!(tempo.status, StatusJadwal::JatuhTempo);
    }

    #[test]
    fn field_entries_are_judged_by_the_age_of_the_newest_entry() {
        let lapangan =
            Kasus { sumber: "LAPANGAN", dataset: "entri_harga", kunci: None, frekuensi: Frekuensi::Harian, sla: 1 };
        let hari = d(2026, 12, 22);
        let f = fakta("STALE_CARRIED_FORWARD", hari, Some(d(2026, 12, 20)), "entri sah 0");
        let segar = jadwal(&lapangan, Some(d(2026, 12, 21)), &f, hari);
        assert_eq!(segar.status, StatusJadwal::Valid);
        assert_eq!((segar.perkiraan_rilis_berikutnya, segar.berlaku_sampai), (None, Some(d(2026, 12, 22))));
        let lama = jadwal(&lapangan, Some(d(2026, 12, 18)), &f, hari);
        assert_eq!(lama.status, StatusJadwal::Kedaluwarsa);
        assert!(lama.rekomendasi.contains("Entri terakhir 18 Des 2026 sudah 4 hari"), "{}", lama.rekomendasi);
        let kosong = jadwal(&lapangan, None, &f, hari);
        assert_eq!((kosong.status, kosong.wajib_tarik), (StatusJadwal::BelumAdaData, false));
    }

    #[test]
    fn statuses_are_decided_in_priority_order() {
        let hari = d(2026, 12, 22);
        let p = Some(d(2026, 10, 1));
        // 1. A skipped run wins over everything, and its action becomes the recommendation.
        let mut f = fakta(
            "SKIPPED",
            hari,
            Some(d(2026, 1, 1)),
            "DILEWATI: id variabel BPS untuk ntp, produksi_padi belum diisi; tindakan: isi BPS_VARIABEL_JSON (id \
             variabel ada di webapi.bps.go.id)",
        );
        f.jumlah_gagal = 3;
        let j = jadwal(&NTP, p, &f, hari);
        assert_eq!((j.status, j.wajib_tarik, j.tarik_ulang_pada), (StatusJadwal::TidakAktif, false, None));
        assert_eq!(
            j.rekomendasi,
            "Isi BPS_VARIABEL_JSON (id variabel ada di webapi.bps.go.id). Alasan dilewati: id variabel BPS untuk ntp, \
             produksi_padi belum diisi."
        );
        // 2. Nothing stored: a pull is required only when one failed.
        let kosong = jadwal(&NTP, None, &fakta("STALE_CARRIED_FORWARD", hari, None, ""), hari);
        assert_eq!((kosong.status, kosong.wajib_tarik), (StatusJadwal::BelumAdaData, false));
        let mut gagal_dulu = fakta("STALE_CARRIED_FORWARD", hari, None, "");
        gagal_dulu.jumlah_gagal = 1;
        let kosong = jadwal(&NTP, None, &gagal_dulu, hari);
        assert_eq!((kosong.status, kosong.wajib_tarik, kosong.tarik_ulang_pada), (StatusJadwal::BelumAdaData, true, Some(hari)));
        let belum = jadwal(&NTP, None, &FaktaTarik::default(), hari);
        assert_eq!(belum.rekomendasi, "Belum pernah ditarik; jalankan crawler untuk sumber ini.");
        // 3. The newest run failed.
        let gagal = jadwal(&NTP, p, &fakta("ERROR", hari, Some(d(2026, 12, 20)), "HTTP 503 dari webapi.bps.go.id"), hari);
        assert_eq!((gagal.status, gagal.wajib_tarik, gagal.tarik_ulang_pada), (StatusJadwal::Gagal, true, Some(hari)));
        assert_eq!(
            gagal.rekomendasi,
            "Tarik terakhir (22 Des 2026) gagal: HTTP 503 dari webapi.bps.go.id. Periksa galatnya lalu tarik ulang \
             hari ini."
        );
        // 4. The newest successful pull is older than the SLA.
        let basi = jadwal(&NTP, p, &fakta("STALE_CARRIED_FORWARD", hari, Some(d(2026, 11, 1)), ""), hari);
        assert_eq!((basi.status, basi.wajib_tarik), (StatusJadwal::Kedaluwarsa, true));
        assert_eq!(
            basi.rekomendasi,
            "Tarik berhasil terakhir 1 Nov 2026 sudah 51 hari lalu (batas 35 hari); tarik ulang sekarang."
        );
        let tanpa_tarik = jadwal(&NTP, p, &FaktaTarik::default(), hari);
        assert_eq!(tanpa_tarik.status, StatusJadwal::Kedaluwarsa);
        // Exactly at the SLA is still fine.
        let batas = jadwal(&NTP, Some(d(2026, 11, 1)), &fakta("FRESH", hari, Some(d(2026, 11, 17)), ""), hari);
        assert_eq!(batas.status, StatusJadwal::Valid);
    }

    #[test]
    fn an_indicator_left_out_on_purpose_is_inactive_until_it_has_data() {
        let hari = d(2026, 12, 22);
        let makanan =
            Kasus {
            kunci: Some("pengeluaran_makanan"),
            dataset: "bps_konsumsi_pendapatan",
            frekuensi: Frekuensi::Tahunan,
            sla: 190,
            ..NTP
        };
        let mut f = fakta("SKIPPED_DUPLICATE", hari, Some(hari), "data sumber identik dengan yang sudah tersimpan");
        f.pesan_segar_terakhir =
            Some("baru 72; catatan: pengeluaran_makanan: sengaja dilewati (BPS_VARIABEL_JSON bernilai \"-\")".into());
        let j = jadwal(&makanan, None, &f, hari);
        assert_eq!((j.status, j.wajib_tarik), (StatusJadwal::TidakAktif, false));
        assert!(j.rekomendasi.contains("pengeluaran_makanan sengaja dilewati"), "{}", j.rekomendasi);
        // Another key without data in the same dataset is simply empty.
        let lain = Kasus { kunci: Some("pengeluaran_per_kapita"), ..makanan };
        assert_eq!(jadwal(&lain, None, &f, hari).status, StatusJadwal::BelumAdaData);
        // Once configured and crawled, the key has a schedule like any other.
        assert_eq!(jadwal(&makanan, Some(d(2025, 1, 1)), &f, hari).status, StatusJadwal::Valid);
    }

    #[test]
    fn the_most_urgent_indicator_with_data_stands_for_its_dataset() {
        let hari = d(2026, 12, 22);
        let f = fakta("SKIPPED_DUPLICATE", hari, Some(hari), "");
        let ntp = jadwal(&NTP, Some(d(2026, 11, 1)), &f, hari);
        let padi = jadwal(&Kasus { kunci: Some("produksi_padi"), frekuensi: Frekuensi::Tahunan, ..NTP }, Some(d(2024, 1, 1)), &f, hari);
        let kosong = jadwal(&Kasus { kunci: Some("lain"), ..NTP }, None, &f, hari);
        let semua = [ntp.clone(), padi.clone(), kosong.clone()];
        assert_eq!(paling_mendesak(&semua), Some(1));
        assert_eq!(paling_mendesak(&[ntp, kosong.clone()]), Some(0));
        assert_eq!(paling_mendesak(std::slice::from_ref(&kosong)), Some(0));
        assert_eq!(paling_mendesak(&[]), None);

        let mut r = RingkasanJadwal::default();
        for j in &semua {
            r.tambah(j);
        }
        assert_eq!((r.valid, r.menunggu_sumber, r.belum_ada_data, r.wajib_tarik), (1, 1, 1, 0));
    }

    #[test]
    fn codes_labels_and_dates_are_as_the_contract_writes_them() {
        for s in StatusJadwal::SEMUA {
            assert_eq!(StatusJadwal::dari_kode(s.kode()), Some(s));
            assert_eq!(serde_json::to_value(s).unwrap(), serde_json::json!(s.kode()));
        }
        assert_eq!(StatusJadwal::dari_kode("jatuh_tempo"), Some(StatusJadwal::JatuhTempo));
        assert_eq!(StatusJadwal::dari_kode("x"), None);
        assert_eq!(Frekuensi::dari_kode("TRIWULAN"), Some(Frekuensi::Triwulanan));
        assert_eq!(Frekuensi::dari_kode("mingguan"), None);
        assert_eq!(label_periode(d(2026, 10, 1), Frekuensi::Triwulanan), "Triwulan IV 2026");
        assert_eq!(label_periode(d(2026, 2, 1), Frekuensi::Bulanan), "Februari 2026");
        assert_eq!(tanggal_id(d(2026, 8, 31)), "31 Agu 2026");
        // 23:30 UTC is already the next day in WIB.
        let malam = d(2026, 12, 21).and_hms_opt(23, 30, 0).unwrap().and_utc();
        assert_eq!(hari_ini_wib(malam), d(2026, 12, 22));
        assert_eq!(info_dataset("BPS", "bps_neraca").sla_hari, 100);
        assert_eq!(info_dataset("BPS_TABLES", "bps_tbl_22_inflasi_yoy_01_makanan").frekuensi, Frekuensi::Bulanan);
        assert_eq!(info_dataset("BPS_TABLES", "bps_tbl_69_tpt_tpak_aceh").frekuensi, Frekuensi::Tahunan);
        assert_eq!(info_dataset("BARU", "x").sla_hari, 3);
        let j = jadwal(&NTP, Some(d(2026, 10, 1)), &fakta("FRESH", d(2026, 12, 2), Some(d(2026, 12, 2)), ""), d(2026, 12, 2));
        let v = serde_json::to_value(&j).unwrap();
        assert_eq!(v["status"], "VALID");
        assert_eq!(v["periode_terakhir"], "2026-10-01");
        assert_eq!(v["perkiraan_rilis_berikutnya"], "2026-12-05");
        assert!(v["tarik_terakhir"].as_str().is_some_and(|t| t.ends_with('Z')), "{v}");
    }
}
