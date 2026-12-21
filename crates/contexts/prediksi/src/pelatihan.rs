//! Training and refreshing registry models: what is sent to the ML service and what its answer becomes.
//! Port of Go `prediksi/usecase/mlops.go`; no I/O here.

use std::collections::BTreeMap;

use chrono::{DateTime, Datelike, NaiveDate, Utc, Weekday};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::proyeksi::Faktor;

pub const HORIZON_LATIH: [i32; 3] = [7, 14, 30];
pub const RIWAYAT_LATIH_HARI: i64 = 180;
/// Source of a series built from validated field entries. Any other value is a `sumber_data.kode`.
pub const SUMBER_ENTRI: &str = "ENTRI";
pub const SUMBER_MODEL: &str = "MODEL";
const NAMA_MODEL: &str = "Seleksi otomatis: naive, seasonal naive, Holt, Holt-Winters";
/// Days of prices the ML service needs before it can test a model at the longest horizon (28 + 30 + 7, 70% filled).
const MIN_HARI_LATIH: usize = 46;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitikHarga {
    pub tanggal: NaiveDate,
    pub nilai: f64,
    pub hujan_lebat: bool,
    pub hari_libur: bool,
}

/// Daily consumer prices of one regency, all from the same source.
#[derive(Debug, Clone, PartialEq)]
pub struct SeriHarga {
    pub kabupaten_kode: String,
    pub sumber: String,
    pub titik: Vec<TitikHarga>,
}

/// Fixed national holidays and Sundays, the calendar the Go service used.
pub fn hari_libur(t: NaiveDate) -> bool {
    t.weekday() == Weekday::Sun
        || matches!((t.month(), t.day()), (1, 1) | (5, 1) | (6, 1) | (8, 17) | (12, 25))
}

/// Keep one source per regency: field entries when they can carry a test, otherwise the source with the most days.
/// Sources are never mixed inside a series, because their price levels differ.
pub fn pilih_sumber(semua: Vec<SeriHarga>) -> Vec<SeriHarga> {
    let mut per_kab: BTreeMap<String, SeriHarga> = BTreeMap::new();
    let nilai = |s: &SeriHarga| {
        let entri = s.sumber == SUMBER_ENTRI;
        (entri && s.titik.len() >= MIN_HARI_LATIH, s.titik.len(), entri)
    };
    for s in semua {
        match per_kab.get(&s.kabupaten_kode) {
            Some(lama) if nilai(lama) >= nilai(&s) => {}
            _ => {
                per_kab.insert(s.kabupaten_kode.clone(), s);
            }
        }
    }
    per_kab.into_values().collect()
}

/// Body of `POST /train`.
pub fn permintaan_latih(komoditas_kode: &str, seri: &[SeriHarga]) -> Value {
    json!({
        "komoditas_kode": komoditas_kode,
        "horizon": HORIZON_LATIH,
        "seri": seri.iter().map(|s| json!({ "id": s.kabupaten_kode, "titik": s.titik })).collect::<Vec<_>>(),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MetrikSeri {
    #[serde(default)]
    pub algoritma: String,
    #[serde(default)]
    pub params: BTreeMap<String, f64>,
    #[serde(default)]
    pub galat_rmse: BTreeMap<String, f64>,
    #[serde(default)]
    pub mape: f64,
    /// Where the prices of this regency come from; refresh and evaluation must use the same source.
    #[serde(default = "sumber_entri")]
    pub sumber_harga: String,
}

fn sumber_entri() -> String {
    SUMBER_ENTRI.into()
}

/// `model_registry.metrics` of a trained model.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MetrikModel {
    pub mape: f64,
    pub rmse: f64,
    pub baseline_mape: f64,
    pub baseline_rmse: f64,
    pub optimistis: bool,
    pub horizon: Vec<i32>,
    pub riwayat_hari: i64,
    pub n_seri_ok: usize,
    pub n_seri_dilewati: usize,
    pub versi_layanan: String,
    pub algoritma: BTreeMap<String, usize>,
    pub seri: BTreeMap<String, MetrikSeri>,
    pub dilewati: BTreeMap<String, String>,
}

/// Body of `POST /refresh`: only regencies that were trained, with the parameters found at training time.
/// `None` when none of them has prices.
pub fn permintaan_segarkan(komoditas_kode: &str, metrik: &MetrikModel, seri: &[SeriHarga]) -> Option<Value> {
    let kirim: Vec<Value> = seri
        .iter()
        .filter_map(|s| {
            let m = metrik.seri.get(&s.kabupaten_kode).filter(|m| m.sumber_harga == s.sumber)?;
            Some(json!({
                "id": s.kabupaten_kode,
                "algoritma": m.algoritma,
                "params": m.params,
                "galat_rmse": m.galat_rmse,
                "titik": s.titik,
            }))
        })
        .collect();
    (!kirim.is_empty()).then(|| {
        let horizon = if metrik.horizon.is_empty() { HORIZON_LATIH.to_vec() } else { metrik.horizon.clone() };
        json!({ "komoditas_kode": komoditas_kode, "horizon": horizon, "seri": kirim })
    })
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct MetrikUji {
    mape: f64,
    rmse: f64,
    baseline_mape: f64,
    baseline_rmse: f64,
    optimistis: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct Ramalan {
    horizon_hari: i32,
    tanggal_target: NaiveDate,
    nilai: i32,
    bawah: i32,
    atas: i32,
    #[serde(default)]
    faktor: Vec<Faktor>,
}

#[derive(Debug, Clone, Deserialize)]
struct HasilSeri {
    id: String,
    status: String,
    #[serde(default)]
    alasan: String,
    #[serde(default)]
    algoritma: String,
    #[serde(default)]
    params: BTreeMap<String, f64>,
    #[serde(default)]
    galat_rmse: BTreeMap<String, f64>,
    #[serde(default)]
    metrik: MetrikUji,
    #[serde(default)]
    harga_dasar: i32,
    #[serde(default)]
    ramalan: Vec<Ramalan>,
}

/// Answer of `POST /train` and `POST /refresh`.
#[derive(Debug, Clone, Deserialize)]
pub struct JawabanMl {
    #[serde(default)]
    versi_layanan: String,
    seri: Vec<HasilSeri>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProyeksiBaru {
    pub kabupaten_kode: String,
    pub tanggal_target: NaiveDate,
    pub horizon_hari: i32,
    pub nilai: i32,
    pub bawah: i32,
    pub atas: i32,
    pub harga_dasar: i32,
    pub faktor: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelBaru {
    pub kode: Option<String>,
    pub komoditas_kode: String,
    pub nama: String,
    pub versi: String,
    pub mape: f64,
    pub algorithm: String,
    pub metrics: Value,
    pub feature_importance: Value,
    pub artefak_uri: String,
    pub catatan: String,
    pub dilatih_pada: DateTime<Utc>,
    pub proyeksi: Vec<ProyeksiBaru>,
}

fn round_2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl JawabanMl {
    pub fn baca(jawaban: Value) -> Result<Self, KernelError> {
        serde_json::from_value(jawaban)
            .map_err(|e| KernelError::Internal(format!("jawaban layanan ML tidak dikenali: {e}")))
    }

    fn berhasil(&self) -> impl Iterator<Item = &HasilSeri> {
        self.seri.iter().filter(|s| s.status == "OK")
    }

    /// Why nothing could be trained or projected, in the words of the ML service.
    pub fn alasan_dilewati(&self) -> Option<&str> {
        self.seri.iter().map(|s| s.alasan.as_str()).find(|a| !a.is_empty())
    }

    /// Projections of every successful series. An answer that breaks the table's rules is refused as a whole.
    pub fn proyeksi(&self, diminta: &[SeriHarga]) -> Result<Vec<ProyeksiBaru>, KernelError> {
        let mut hasil = Vec::new();
        for s in self.berhasil() {
            if s.harga_dasar <= 0 || !diminta.iter().any(|d| d.kabupaten_kode == s.id) {
                return Err(KernelError::Internal(format!("layanan ML menjawab seri {:?} yang tidak valid", s.id)));
            }
            for r in &s.ramalan {
                if r.horizon_hari <= 0 || r.bawah <= 0 || r.bawah > r.nilai || r.nilai > r.atas {
                    return Err(KernelError::Internal(format!("proyeksi seri {:?} tidak valid", s.id)));
                }
                hasil.push(ProyeksiBaru {
                    kabupaten_kode: s.id.clone(),
                    tanggal_target: r.tanggal_target,
                    horizon_hari: r.horizon_hari,
                    nilai: r.nilai,
                    bawah: r.bawah,
                    atas: r.atas,
                    harga_dasar: s.harga_dasar,
                    faktor: json!(r.faktor),
                });
            }
        }
        Ok(hasil)
    }

    /// Candidate model for the registry; `None` when no series could be trained.
    pub fn model(
        &self,
        komoditas_kode: &str,
        sekarang: DateTime<Utc>,
        diminta: &[SeriHarga],
    ) -> Result<Option<ModelBaru>, KernelError> {
        let n = self.berhasil().count();
        if n == 0 {
            return Ok(None);
        }
        let proyeksi = self.proyeksi(diminta)?;
        let rata = |ambil: fn(&MetrikUji) -> f64| self.berhasil().map(|s| ambil(&s.metrik)).sum::<f64>() / n as f64;
        let sumber_dari = |id: &str| {
            diminta.iter().find(|d| d.kabupaten_kode == id).map_or_else(sumber_entri, |d| d.sumber.clone())
        };
        let mut metrik = MetrikModel {
            mape: rata(|m| m.mape),
            rmse: rata(|m| m.rmse),
            baseline_mape: rata(|m| m.baseline_mape),
            baseline_rmse: rata(|m| m.baseline_rmse),
            optimistis: self.berhasil().any(|s| s.metrik.optimistis),
            horizon: HORIZON_LATIH.to_vec(),
            riwayat_hari: RIWAYAT_LATIH_HARI,
            n_seri_ok: n,
            n_seri_dilewati: self.seri.len() - n,
            versi_layanan: self.versi_layanan.clone(),
            ..MetrikModel::default()
        };
        for s in &self.seri {
            if s.status == "OK" {
                *metrik.algoritma.entry(s.algoritma.clone()).or_default() += 1;
                metrik.seri.insert(
                    s.id.clone(),
                    MetrikSeri {
                        algoritma: s.algoritma.clone(),
                        params: s.params.clone(),
                        galat_rmse: s.galat_rmse.clone(),
                        mape: s.metrik.mape,
                        sumber_harga: sumber_dari(&s.id),
                    },
                );
            } else {
                metrik.dilewati.insert(s.id.clone(), s.alasan.clone());
            }
        }
        if !(metrik.mape.is_finite() && metrik.mape >= 0.0) {
            return Err(KernelError::Internal("MAPE dari layanan ML tidak valid".into()));
        }

        let versi = format!("ml-{}", sekarang.format("%Y%m%d-%H%M%S"));
        let kode = format!("MDL-{komoditas_kode}-{versi}");
        Ok(Some(ModelBaru {
            kode: (kode.len() <= 64).then_some(kode),
            komoditas_kode: komoditas_kode.into(),
            nama: NAMA_MODEL.into(),
            versi,
            mape: round_2(metrik.mape),
            algorithm: metrik.algoritma.iter().map(|(a, n)| format!("{a}×{n}")).collect::<Vec<_>>().join(", "),
            feature_importance: self.importansi(),
            artefak_uri: format!("ml://garda-ml/{}", self.versi_layanan),
            catatan: catatan(&metrik),
            metrics: json!(metrik),
            dilatih_pada: sekarang,
            proyeksi,
        }))
    }

    /// Share of each factor in the absolute contributions of all projections.
    fn importansi(&self) -> Value {
        let mut jumlah: BTreeMap<&str, f64> = BTreeMap::new();
        for f in self.berhasil().flat_map(|s| &s.ramalan).flat_map(|r| &r.faktor) {
            *jumlah.entry(&f.nama).or_default() += f.kontribusi.abs();
        }
        let total: f64 = jumlah.values().sum();
        if total <= 0.0 {
            return json!([]);
        }
        let mut urut: Vec<(&str, f64)> = jumlah.into_iter().collect();
        urut.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        urut.iter()
            .map(|(nama, v)| json!({ "nama": nama, "bobot": (v / total * 1000.0).round() / 1000.0 }))
            .collect()
    }
}

fn catatan(m: &MetrikModel) -> String {
    let mut teks = format!(
        "Dilatih otomatis dari entri harga konsumen tervalidasi (rata-rata harian per kabupaten, {} hari terakhir). \
         MAPE dan RMSE dari backtest walk-forward pada lipatan uji yang tidak ikut memilih model; baseline = harga \
         terakhir dipertahankan. Bukan jaminan akurasi ke depan.",
        m.riwayat_hari
    );
    let resmi: Vec<&str> = m.seri.values().map(|s| s.sumber_harga.as_str()).filter(|s| *s != SUMBER_ENTRI).collect();
    if !resmi.is_empty() {
        let mut kode = resmi.clone();
        kode.sort_unstable();
        kode.dedup();
        teks.push_str(&format!(
            " {} kabupaten memakai harga resmi {} karena entri lapangan belum cukup.",
            resmi.len(),
            kode.join(", ")
        ));
    }
    if m.optimistis {
        teks.push_str(" Sebagian seri terlalu pendek untuk dipisah, sehingga metriknya optimistis.");
    }
    if m.n_seri_dilewati > 0 {
        teks.push_str(&format!(" {} kabupaten dilewati karena riwayat tidak memadai.", m.n_seri_dilewati));
    }
    teks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seri(kab: &str, sumber: &str, n: usize) -> SeriHarga {
        let awal = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
        SeriHarga {
            kabupaten_kode: kab.into(),
            sumber: sumber.into(),
            titik: (0..n)
                .map(|i| TitikHarga {
                    tanggal: awal + chrono::TimeDelta::days(i as i64),
                    nilai: 40_000.0,
                    hujan_lebat: false,
                    hari_libur: false,
                })
                .collect(),
        }
    }

    fn jawaban() -> JawabanMl {
        let ramalan = |nilai: i32| {
            json!([{
                "horizon_hari": 14, "tanggal_target": "2026-12-24", "nilai": nilai, "bawah": nilai - 500,
                "atas": nilai + 500,
                "faktor": [
                    { "nama": "Tren harga", "kontribusi": -3.0, "detail": "" },
                    { "nama": "Pola musiman mingguan", "kontribusi": 1.0, "detail": "" },
                ],
            }])
        };
        JawabanMl::baca(json!({
            "versi_layanan": "0.2.0",
            "seri": [
                { "id": "1171", "status": "OK", "algoritma": "holt", "params": { "alpha": 0.4 },
                  "galat_rmse": { "14": 700.0 }, "harga_dasar": 40_000, "ramalan": ramalan(39_000),
                  "metrik": { "mape": 4.0, "rmse": 900.0, "baseline_mape": 5.0, "baseline_rmse": 1000.0 } },
                { "id": "1174", "status": "OK", "algoritma": "naive", "params": {}, "galat_rmse": { "14": 700.0 },
                  "harga_dasar": 41_000, "ramalan": ramalan(41_000),
                  "metrik": { "mape": 6.006, "rmse": 1100.0, "baseline_mape": 6.0, "baseline_rmse": 1100.0,
                              "optimistis": true } },
                { "id": "1107", "status": "DILEWATI", "alasan": "riwayat 40 hari kurang" },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn field_entries_win_only_when_they_can_carry_a_test() {
        let dipilih = pilih_sumber(vec![
            seri("1171", SUMBER_ENTRI, 60),
            seri("1171", "SRC-BI", 170),
            seri("1174", SUMBER_ENTRI, 5),
            seri("1174", "SRC-BI", 90),
            seri("1107", "SRC-BI", 3),
        ]);
        let ringkas: Vec<(&str, &str)> =
            dipilih.iter().map(|s| (s.kabupaten_kode.as_str(), s.sumber.as_str())).collect();
        assert_eq!(ringkas, [("1107", "SRC-BI"), ("1171", "ENTRI"), ("1174", "SRC-BI")]);
    }

    #[test]
    fn answer_becomes_a_candidate_with_its_parameters_and_reasons() {
        let diminta = [seri("1171", SUMBER_ENTRI, 60), seri("1174", "SRC-BI", 90), seri("1107", "SRC-BI", 40)];
        let sekarang = DateTime::parse_from_rfc3339("2026-12-10T05:06:07Z").unwrap().to_utc();
        let m = jawaban().model("CBM-KRT", sekarang, &diminta).unwrap().unwrap();
        assert_eq!(m.kode.as_deref(), Some("MDL-CBM-KRT-ml-20261210-050607"));
        assert_eq!((m.mape, m.algorithm.as_str()), (5.0, "holt×1, naive×1"));
        assert_eq!(m.metrics["seri"]["1174"]["sumber_harga"], "SRC-BI");
        assert_eq!(m.metrics["dilewati"]["1107"], "riwayat 40 hari kurang");
        assert_eq!(m.feature_importance[0], json!({ "nama": "Tren harga", "bobot": 0.75 }));
        assert_eq!(m.proyeksi.len(), 2);
        assert!(m.catatan.contains("harga resmi SRC-BI") && m.catatan.contains("optimistis"));

        // The stored metrics drive a refresh: same parameters, same price source, untrained regencies left out.
        let metrik: MetrikModel = serde_json::from_value(m.metrics).unwrap();
        let body = permintaan_segarkan("CBM-KRT", &metrik, &diminta).unwrap();
        assert_eq!(body["horizon"], json!([7, 14, 30]));
        assert_eq!(body["seri"].as_array().map(Vec::len), Some(2));
        assert_eq!(body["seri"][0]["params"]["alpha"], 0.4);
        assert!(permintaan_segarkan("CBM-KRT", &metrik, &[seri("1174", SUMBER_ENTRI, 90)]).is_none());
    }

    #[test]
    fn broken_or_empty_answers_never_become_projections() {
        let diminta = [seri("1171", SUMBER_ENTRI, 60)];
        // 1174 was never asked for.
        assert!(jawaban().proyeksi(&diminta).is_err());
        let mut terbalik = jawaban();
        terbalik.seri.truncate(1);
        terbalik.seri[0].ramalan[0].bawah = 60_000;
        assert!(terbalik.proyeksi(&diminta).is_err());

        let kosong = JawabanMl::baca(json!({ "seri": [{ "id": "1171", "status": "DILEWATI", "alasan": "kurang" }] }));
        let kosong = kosong.unwrap();
        assert_eq!(kosong.model("CBM-KRT", Utc::now(), &diminta), Ok(None));
        assert_eq!(kosong.alasan_dilewati(), Some("kurang"));
    }

    #[test]
    fn sundays_and_fixed_holidays_are_flagged() {
        let hari = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert!(hari_libur(hari(12, 20)) && hari_libur(hari(12, 25)) && hari_libur(hari(8, 17)));
        assert!(!hari_libur(hari(12, 21)));
    }
}
