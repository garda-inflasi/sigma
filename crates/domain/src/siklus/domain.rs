//! Pure decision engine for `siklus_ekonomi`, driven by the rules in `aturan_siklus` (migration 000125).
//!
//! It depends only on its input: no database and no clock of its own. Both the worker job and the manual
//! HTTP evaluation use it through `postgres_primary::siklus_engine`.

use std::cmp::Ordering;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum KodeSiklus {
    Normal,
    Tekanan,
    Surplus,
}

impl KodeSiklus {
    pub fn as_db_str(self) -> &'static str {
        match self {
            Self::Normal => "NORMAL",
            Self::Tekanan => "TEKANAN",
            Self::Surplus => "SURPLUS",
        }
    }

    pub fn from_db_str(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "TEKANAN" => Self::Tekanan,
            "SURPLUS" => Self::Surplus,
            _ => Self::Normal,
        }
    }

    /// Breaks a priority tie: TEKANAN before SURPLUS.
    fn rank(self) -> u8 {
        match self {
            Self::Tekanan => 1,
            Self::Surplus => 2,
            Self::Normal => 3,
        }
    }
}

/// What a rule measures, with the parameters of that indicator.
#[derive(Debug, Clone, PartialEq)]
pub enum Indikator {
    /// Alerts that are not `SELESAI`, of one kind and at least this severity.
    AlertEws { jenis: String, severity_min: String, jumlah_min: i32 },
    /// Filled share of operational cold storage, in percent.
    UtilisasiStok { ambang: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct AturanSiklus {
    pub id: i64,
    pub kode: String,
    pub siklus: KodeSiklus,
    pub indikator: Indikator,
    pub prioritas: i32,
    /// Hours without any trigger before the cycle is released.
    pub pulih_jam: i32,
}

/// One rule with its measurement.
#[derive(Debug, Clone, PartialEq)]
pub struct HasilAturan {
    pub aturan: AturanSiklus,
    /// `None` when there is nothing to measure (no operational cold storage): the rule then never triggers.
    pub nilai: Option<f64>,
    /// Example alert codes, worst and newest first.
    pub rujukan: Vec<String>,
    pub rincian: String,
}

impl HasilAturan {
    /// Thresholds are inclusive.
    pub fn memicu(&self) -> bool {
        let Some(nilai) = self.nilai else { return false };
        match &self.aturan.indikator {
            Indikator::AlertEws { jumlah_min, .. } => nilai >= f64::from(*jumlah_min),
            Indikator::UtilisasiStok { ambang } => nilai >= *ambang,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiklusAktif {
    pub siklus: KodeSiklus,
    pub pulih_sejak: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PemicuAlasan {
    pub aturan: String,
    pub siklus: KodeSiklus,
    pub indikator: &'static str,
    pub nilai: f64,
    pub ambang: f64,
    pub satuan: &'static str,
    pub prioritas: i32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rujukan: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rincian: String,
}

/// Stored in `siklus_ekonomi.alasan` when a cycle starts and in `penilaian` after every evaluation.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Alasan {
    pub ringkasan: String,
    pub pemicu: Vec<PemicuAlasan>,
    pub ditekan: Vec<PemicuAlasan>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Keputusan {
    pub siklus: KodeSiklus,
    /// The active cycle must be closed and this one opened.
    pub ganti: bool,
    /// New recovery marker of a kept cycle; `None` clears it.
    pub pulih_sejak: Option<DateTime<Utc>>,
    pub alasan: Alasan,
}

enum Sebab {
    Awal,
    Masuk,
    Geser,
    Pulih { jam: i32 },
}

/// Decide which cycle must be active.
///
/// 1. Rules are ordered by priority, then TEKANAN before SURPLUS, then id. The first triggering rule wins.
/// 2. From NORMAL (or no cycle) the winner starts immediately: EWS alerts are already damped.
/// 3. A cycle that is still triggered stays, unless a rule of another cycle ranks higher.
/// 4. A cycle that is no longer triggered waits out its recovery time (largest `pulih_jam` of its rules)
///    before it is released, so it cannot flicker. A higher ranked rule still takes over at once.
/// 5. An active cycle without any rule of its own has no recovery time.
pub fn putuskan(sekarang: DateTime<Utc>, aktif: Option<SiklusAktif>, hasil: &[HasilAturan]) -> Keputusan {
    let mut hasil: Vec<&HasilAturan> = hasil.iter().filter(|h| h.aturan.siklus != KodeSiklus::Normal).collect();
    hasil.sort_by(|a, b| urutan(&a.aturan, &b.aturan));
    let memicu: Vec<&HasilAturan> = hasil.iter().copied().filter(|h| h.memicu()).collect();
    let pemenang = memicu.first().map(|h| &h.aturan);

    let Some(aktif) = aktif else {
        return ganti(pemenang.map_or(KodeSiklus::Normal, |a| a.siklus), Sebab::Awal, KodeSiklus::Normal, &memicu);
    };
    let kini = aktif.siklus;
    if kini == KodeSiklus::Normal {
        return match pemenang {
            Some(a) => ganti(a.siklus, Sebab::Masuk, kini, &memicu),
            None => tetap(kini, None, "Siklus tetap NORMAL: tidak ada aturan yang memicu.".into(), &memicu),
        };
    }

    let (sendiri, lain): (Vec<&HasilAturan>, Vec<&HasilAturan>) = memicu.iter().partition(|h| h.aturan.siklus == kini);
    if !sendiri.is_empty() {
        return match pemenang {
            Some(a) if a.siklus != kini => ganti(a.siklus, Sebab::Geser, kini, &memicu),
            _ => tetap(
                kini,
                None,
                format!("Siklus tetap {}: {}.{}", kini.as_db_str(), daftar(&sendiri), kalimat_ditekan(&lain)),
                &memicu,
            ),
        };
    }

    let aturan_kini: Vec<&AturanSiklus> = hasil.iter().map(|h| &h.aturan).filter(|a| a.siklus == kini).collect();
    if let Some(a) = pemenang
        && aturan_kini.first().is_none_or(|own| urutan(a, own) == Ordering::Less)
    {
        return ganti(a.siklus, Sebab::Geser, kini, &memicu);
    }

    let jam = aturan_kini.iter().map(|a| a.pulih_jam).max().unwrap_or(0);
    // A marker in the future (clock moved back) counts as now.
    let sejak = aktif.pulih_sejak.filter(|t| *t <= sekarang).unwrap_or(sekarang);
    let sisa = TimeDelta::hours(i64::from(jam)) - (sekarang - sejak);
    if sisa <= TimeDelta::zero() {
        return ganti(pemenang.map_or(KodeSiklus::Normal, |a| a.siklus), Sebab::Pulih { jam }, kini, &memicu);
    }
    let kode = kini.as_db_str();
    let sisa_jam = (sisa.num_milliseconds() as f64 / 3_600_000.0).ceil() as i64;
    let mut ringkasan = format!(
        "Siklus tetap {kode}: tidak ada aturan {kode} yang memicu; masa pulih {jam} jam, sisa sekitar {sisa_jam} jam."
    );
    if !memicu.is_empty() {
        ringkasan.push_str(&format!(
            " Aturan {} memicu ({}) dan menunggu masa pulih selesai.",
            daftar_siklus(&memicu),
            daftar(&memicu)
        ));
    }
    tetap(kini, Some(sejak), ringkasan, &memicu)
}

fn urutan(a: &AturanSiklus, b: &AturanSiklus) -> Ordering {
    (a.prioritas, a.siklus.rank(), a.id).cmp(&(b.prioritas, b.siklus.rank(), b.id))
}

fn tetap(
    siklus: KodeSiklus,
    pulih_sejak: Option<DateTime<Utc>>,
    ringkasan: String,
    memicu: &[&HasilAturan],
) -> Keputusan {
    Keputusan { siklus, ganti: false, pulih_sejak, alasan: alasan(ringkasan, siklus, memicu) }
}

fn alasan(ringkasan: String, siklus: KodeSiklus, memicu: &[&HasilAturan]) -> Alasan {
    let (pemicu, ditekan) = memicu.iter().partition::<Vec<&HasilAturan>, _>(|h| h.aturan.siklus == siklus);
    let isi = |daftar: Vec<&HasilAturan>| daftar.into_iter().map(pemicu_alasan).collect();
    Alasan { ringkasan, pemicu: isi(pemicu), ditekan: isi(ditekan) }
}

fn ganti(ke: KodeSiklus, sebab: Sebab, dari: KodeSiklus, memicu: &[&HasilAturan]) -> Keputusan {
    let (pemicu, ditekan): (Vec<&HasilAturan>, Vec<&HasilAturan>) = memicu.iter().partition(|h| h.aturan.siklus == ke);
    let (dari, tujuan, sebab_teks) = (dari.as_db_str(), ke.as_db_str(), daftar(&pemicu));
    let normal = ke == KodeSiklus::Normal;
    let kalimat = match sebab {
        Sebab::Awal if normal => "Siklus awal NORMAL: tidak ada aturan yang memicu.".to_string(),
        Sebab::Awal => format!("Siklus awal {tujuan}: {sebab_teks}."),
        Sebab::Masuk => format!("Berpindah dari NORMAL ke {tujuan}: {sebab_teks}."),
        Sebab::Geser => format!(
            "Berpindah dari {dari} ke {tujuan}: aturan {tujuan} berprioritas lebih tinggi memicu ({sebab_teks})."
        ),
        Sebab::Pulih { jam } if normal => {
            format!("Kembali ke NORMAL: tidak ada aturan {dari} yang memicu selama {jam} jam.")
        }
        Sebab::Pulih { jam } => format!(
            "Berpindah dari {dari} ke {tujuan}: tidak ada aturan {dari} yang memicu selama {jam} jam, \
             sedangkan aturan {tujuan} memicu ({sebab_teks})."
        ),
    };
    Keputusan {
        siklus: ke,
        ganti: true,
        pulih_sejak: None,
        alasan: alasan(kalimat + &kalimat_ditekan(&ditekan), ke, memicu),
    }
}

fn kalimat_ditekan(ditekan: &[&HasilAturan]) -> String {
    if ditekan.is_empty() {
        return String::new();
    }
    format!(
        " Aturan {} ikut memicu ({}) tetapi tidak diutamakan karena prioritasnya lebih rendah.",
        daftar_siklus(ditekan),
        daftar(ditekan)
    )
}

fn daftar(hasil: &[&HasilAturan]) -> String {
    hasil.iter().map(|h| deskripsi(h)).collect::<Vec<_>>().join("; ")
}

fn daftar_siklus(hasil: &[&HasilAturan]) -> String {
    let mut out: Vec<&str> = Vec::new();
    for h in hasil {
        let kode = h.aturan.siklus.as_db_str();
        if !out.contains(&kode) {
            out.push(kode);
        }
    }
    out.join(" dan ")
}

fn deskripsi(h: &HasilAturan) -> String {
    let nilai = format_angka(h.nilai.unwrap_or(0.0));
    match &h.aturan.indikator {
        Indikator::AlertEws { jenis, severity_min, jumlah_min } => {
            let minimal = if *jumlah_min > 1 { format!(" (minimal {jumlah_min})") } else { String::new() };
            format!("{nilai} alert {jenis} ≥ {severity_min}{minimal}")
        }
        Indikator::UtilisasiStok { ambang } => format!("utilisasi stok {nilai}% ≥ {}%", format_angka(*ambang)),
    }
}

fn pemicu_alasan(h: &HasilAturan) -> PemicuAlasan {
    let (indikator, satuan, ambang) = match &h.aturan.indikator {
        Indikator::AlertEws { jumlah_min, .. } => ("ALERT_EWS", "alert", f64::from(*jumlah_min)),
        Indikator::UtilisasiStok { ambang } => ("UTILISASI_STOK", "%", *ambang),
    };
    PemicuAlasan {
        aturan: h.aturan.kode.clone(),
        siklus: h.aturan.siklus,
        indikator,
        nilai: h.nilai.unwrap_or(0.0),
        ambang,
        satuan,
        prioritas: h.aturan.prioritas,
        rujukan: h.rujukan.clone(),
        rincian: h.rincian.clone(),
    }
}

/// Indonesian number for sentences: at most one decimal, with a comma (`3`, `85,6`).
pub fn format_angka(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map_or_else(|| s.replace('.', ","), str::to_string)
}
