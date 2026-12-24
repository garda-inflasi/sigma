//! JSON of the published ML results: the `ml` block attached to dashboard pages, and the shared shapes of cycles and
//! source freshness.
//!
//! Every block says for itself whether it is available and why not. Region scope and permissions are checked per
//! block, because a page may be visible to people who may not see ML results.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, SecondsFormat, TimeDelta, Utc};
use kernel::{KernelError, Principal};
use postgres_primary::ml_terbit_ops::{BlokSiklus, ForecastTerbit, InflasiBps, PerubahanHarga, SiklusMl};
use postgres_primary::{CakupanPeran, PgMlTerbitOps};
use prediksi::kesegaran::{Asal, KonteksProyeksi, Peringatan, rapikan_jalur};
use prediksi::proyeksi::{KABUPATEN_BAWAAN, TitikProyeksi, perubahan_pct};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::live::G1LiveDeps;

/// The page itself is already answered; ML results may not hold it back longer than this.
const ANGGARAN: Duration = Duration::from_millis(3500);
const MAKS_SINYAL_RINGKAS: usize = 5;
const MAKS_SINYAL: usize = 200;

const IZIN_PREDIKSI: &str = "prediksi.lihat";
const IZIN_EWS: &str = "ews.lihat";
const IZIN_SUMBER: &str = "sumber.lihat";

const TANPA_IZIN: &str = "TANPA_IZIN";
const TIDAK_DIKONFIGURASI: &str = "TIDAK_DIKONFIGURASI";
const PENYIMPANAN_TIDAK_TERSEDIA: &str = "PENYIMPANAN_TIDAK_TERSEDIA";
const PENYIMPANAN_LAMBAT: &str = "PENYIMPANAN_LAMBAT";
const BELUM_ADA_SIKLUS: &str = "BELUM_ADA_SIKLUS";
const CYCLE_ID_TIDAK_VALID: &str = "CYCLE_ID_TIDAK_VALID";
const SIKLUS_TIDAK_DITEMUKAN: &str = "SIKLUS_TIDAK_DITEMUKAN";
const SIKLUS_BELUM_FINAL: &str = "SIKLUS_BELUM_FINAL";
const TIDAK_ADA_DATA: &str = "TIDAK_ADA_DATA";
const WILAYAH_TANPA_DATA: &str = "WILAYAH_TANPA_DATA";
const LUAR_CAKUPAN: &str = "LUAR_CAKUPAN";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blok {
    Inflasi,
    ForecastRingkas,
    Forecast,
    Model,
    Ews,
    EwsRingkas,
    Wilayah,
    Kesegaran,
    Makro,
}

/// Blocks attached to a GET route, by its template.
pub fn blok_untuk(rute: &str) -> &'static [Blok] {
    use Blok::{Ews, EwsRingkas, Forecast, ForecastRingkas, Inflasi, Kesegaran, Makro, Model, Wilayah};
    match rute {
        "/v1/siklus/aktif" => &[Inflasi],
        "/v1/dashboard/eksekutif" => &[Inflasi, Model, EwsRingkas, Kesegaran, Makro, Wilayah],
        r if r.starts_with("/v1/dashboard/operasional/") => &[ForecastRingkas, EwsRingkas],
        "/v1/prediksi" | "/v1/prediksi/registri" => &[ForecastRingkas, Model],
        "/v1/prediksi/ml" | "/v1/kpi" | "/v1/kpi/{kode}/riwayat" => &[Model],
        "/v1/prediksi/{kode}" => &[Forecast],
        "/v1/ews" | "/v1/ews/{id}" => &[Ews],
        "/v1/spasial/wilayah" | "/v1/spasial/neraca" | "/v1/spasial/geometri" => &[Wilayah],
        "/v1/sumber-data" | "/v1/sumber-data/pipeline" | "/v1/sumber-data/{id}" => &[Kesegaran],
        "/v1/policy-brief" | "/v1/policy-brief/{id}" => &[Inflasi, Makro],
        _ => &[],
    }
}

/// What the attachment needs to know about the request it belongs to.
#[derive(Debug, Clone)]
pub struct Permintaan {
    pub rute: String,
    /// Last path segment: the commodity code or alert id of a detail route.
    pub akhir: String,
    pub query: BTreeMap<String, String>,
    pub principal: Option<Principal>,
}

impl Permintaan {
    fn query(&self, kunci: &str) -> Option<&str> {
        self.query.get(kunci).map(|v| v.trim()).filter(|v| !v.is_empty())
    }

    fn boleh(&self, izin: &str) -> bool {
        self.principal.as_ref().is_some_and(|p| p.has_permission(izin))
    }
}

fn waktu(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn bulat(v: f64, digit: i32) -> f64 {
    let k = 10f64.powi(digit);
    (v * k).round() / k
}

pub fn cycle_id_valid(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 13
        && b[0] == b'C'
        && b[9] == b'T'
        && b[12] == b'Z'
        && [&b[1..9], &b[10..12]].iter().all(|s| s.iter().all(u8::is_ascii_digit))
}

fn label_target(target: Option<&str>) -> Option<&'static str> {
    match target? {
        "RESMI_BPS" => Some("Inflasi resmi BPS"),
        "INDEKS_PANGAN" => Some("Indeks harga pangan PIHPS (bukan inflasi resmi)"),
        _ => None,
    }
}

fn kelayakan(layak: Option<bool>) -> &'static str {
    match layak {
        Some(true) => "LAYAK",
        Some(false) => "TIDAK_LAYAK",
        None => "TIDAK_DIKETAHUI",
    }
}

fn tingkat(kode: &str) -> &'static str {
    if kode.len() <= 2 { "PROVINSI" } else { "KABUPATEN" }
}

fn atau(v: &Value, bila_null: Value) -> Value {
    if v.is_null() { bila_null } else { v.clone() }
}

/// `model_metrics` with an explicit verdict: a classifier that failed its holdout must not look usable.
fn metrik_model(m: &Value) -> Value {
    let mut klasifikasi = m["klasifikasi"].clone();
    if klasifikasi.is_object() {
        klasifikasi["kelayakan"] = json!(kelayakan(klasifikasi["layak"].as_bool()));
    }
    json!({ "klasifikasi": klasifikasi, "regresi": m["regresi"].clone() })
}

fn siklus_ringkas(s: &SiklusMl) -> Value {
    json!({
        "cycle_id": s.cycle_id,
        "cycle_timestamp": waktu(s.cycle_timestamp),
        "data_cutoff": s.data_cutoff,
        "status": s.status,
        "target_inflasi": s.target_inflasi,
        "label_target": label_target(s.target_inflasi.as_deref()),
    })
}

/// One cycle as listed by `/v1/ml/cycles`; the crawl state it was trained on needs `sumber.lihat`.
pub fn siklus_json(s: &SiklusMl, dengan_kesegaran: bool) -> Value {
    let mut v = siklus_ringkas(s);
    v["final"] = json!(s.is_final());
    v["duration_ms"] = json!(s.duration_ms);
    v["pesan"] = json!(s.pesan);
    v["versi_kode"] = json!(s.versi_kode);
    v["jumlah"] = atau(&s.jumlah, json!({}));
    v["model_metrics"] = metrik_model(&s.model_metrics);
    if dengan_kesegaran {
        v["source_freshness"] = atau(&s.source_freshness, json!([]));
    }
    v
}

fn sinyal_json(s: &Value) -> Value {
    let aktif = s["aktif"].as_bool().unwrap_or(false);
    let mut v = s.clone();
    v["menjadi_alert"] = json!(aktif && s["severity"].as_str().is_some_and(|x| x != "INFO"));
    v
}

fn ringkasan_sinyal<'a>(sinyal: impl Iterator<Item = &'a Value>) -> Value {
    let (mut kritis, mut siaga, mut waspada, mut info) = (0, 0, 0, 0);
    for s in sinyal {
        match s["severity"].as_str() {
            Some("KRITIS") => kritis += 1,
            Some("SIAGA") => siaga += 1,
            Some("WASPADA") => waspada += 1,
            _ => info += 1,
        }
    }
    json!({
        "aktif": kritis + siaga + waspada + info,
        "kritis": kritis, "siaga": siaga, "waspada": waspada, "info": info,
    })
}

/// Category of the newest run; an identical re-crawl confirms that the stored data is still current.
fn kategori_run(run: &Value) -> &'static str {
    if run.is_null() {
        return "BELUM_ADA_RUN_TERJADWAL";
    }
    if run["dilewati"].as_bool() == Some(true) {
        return "DILEWATI";
    }
    match run["status"].as_str() {
        Some("FRESH" | "SKIPPED_DUPLICATE") => "SEGAR",
        Some("STALE_CARRIED_FORWARD") => "BASI",
        _ => "GAGAL",
    }
}

fn susun_kesegaran(
    sumber: Vec<Value>,
    siklus: Option<&SiklusMl>,
    alasan_siklus: Option<&str>,
    sinyal: &[Value],
    sekarang: DateTime<Utc>,
) -> Value {
    let hari_ini = (sekarang + TimeDelta::hours(7)).date_naive();
    let mut hitung = BTreeMap::from([("SEGAR", 0), ("BASI", 0), ("GAGAL", 0), ("DILEWATI", 0)]);
    let mut belum_ada = 0;
    let sumber: Vec<Value> = sumber
        .into_iter()
        .map(|mut s| {
            let kategori = kategori_run(&s["run_terakhir"]);
            match hitung.get_mut(kategori) {
                Some(n) => *n += 1,
                None => belum_ada += 1,
            }
            // A forecast dataset reaches into the future; it is as new as it can be.
            let umur = s["last_available_date"]
                .as_str()
                .and_then(|d| d.parse::<NaiveDate>().ok())
                .map(|d| (hari_ini - d).num_days().max(0));
            s["kategori"] = json!(kategori);
            s["status"] = s["run_terakhir"]["status"].clone();
            s["pesan"] = json!(s["run_terakhir"]["pesan"].as_str().unwrap_or(""));
            s["umur_hari"] = json!(umur);
            s["menurut_siklus"] = Value::Null;
            s
        })
        .collect();
    let mut v = json!({
        "tersedia": !sumber.is_empty(),
        "sumber_data": "CRAWL_RUNS",
        "dihitung_pada": waktu(sekarang),
        "siklus": siklus.map(siklus_ringkas),
        "ringkasan": {
            "segar": hitung["SEGAR"],
            "basi": hitung["BASI"],
            "gagal": hitung["GAGAL"],
            "dilewati": hitung["DILEWATI"],
            "belum_ada_run_terjadwal": belum_ada,
        },
        "sumber": sumber,
        "sinyal_sumber": sinyal
            .iter()
            .filter(|s| s["jenis"] == "SUMBER_DATA" && s["aktif"] == true)
            .map(sinyal_json)
            .collect::<Vec<_>>(),
    });
    if v["tersedia"] == false {
        v["alasan"] = json!(TIDAK_ADA_DATA);
    }
    if let Some(s) = siklus {
        v["cycle_id"] = json!(s.cycle_id);
        v["cycle_timestamp"] = json!(waktu(s.cycle_timestamp));
    } else if let Some(a) = alasan_siklus {
        v["alasan_siklus"] = json!(a);
    }
    v
}

/// Freshness of every crawled dataset, with the source signals of the newest cycle.
pub async fn kesegaran(ops: &PgMlTerbitOps) -> Result<Value, KernelError> {
    let sumber = ops.kesegaran().await?;
    let siklus = ops.siklus_terbaru().await?;
    let sinyal = match &siklus {
        Some(s) => ops.blok(&s.cycle_id, BlokSiklus::Sinyal).await?,
        None => Vec::new(),
    };
    Ok(susun_kesegaran(sumber, siklus.as_ref(), Some(BELUM_ADA_SIKLUS), &sinyal, Utc::now()))
}

fn hari_ini_wib() -> NaiveDate {
    (Utc::now() + TimeDelta::hours(7)).date_naive()
}

/// The published curve as it may be shown: only days after the cutoff, a positive median and an ordered band
/// (`p10 <= p50 <= p90`). A horizon the worker left empty stays empty. The notes say what had to be dropped or fixed.
fn kurva_aman(f: &ForecastTerbit) -> (Vec<Value>, Vec<Peringatan>) {
    let cutoff = f.cutoff();
    let mut jalur: Vec<TitikProyeksi> = f
        .kurva
        .iter()
        .filter_map(|t| {
            Some(TitikProyeksi {
                horizon_hari: t.horizon,
                tanggal: t.tanggal,
                nilai: t.p50?,
                bawah: t.p10,
                atas: t.p90,
            })
        })
        .collect();
    let peringatan = rapikan_jalur(&mut jalur, cutoff);
    let mut kurva: Vec<(i32, Value)> = jalur
        .iter()
        .map(|t| {
            let titik = json!({
                "horizon": t.horizon_hari, "tanggal": t.tanggal, "p10": t.bawah, "p50": t.nilai, "p90": t.atas,
                "perubahan_p50_pct": perubahan_pct(Some(t.nilai), f.harga_terakhir),
            });
            (t.horizon_hari, titik)
        })
        .collect();
    kurva.extend(f.kurva.iter().filter(|t| t.p50.is_none() && cutoff.is_none_or(|c| t.tanggal > c)).map(
        |t| {
            let titik = json!({
                "horizon": t.horizon, "tanggal": t.tanggal, "p10": null, "p50": null, "p90": null,
                "perubahan_p50_pct": null,
            });
            (t.horizon, titik)
        },
    ));
    kurva.sort_by_key(|(h, _)| *h);
    (kurva.into_iter().map(|(_, t)| t).collect(), peringatan)
}

/// Age and notes of a forecast before its observed series are known.
fn konteks_forecast(f: &ForecastTerbit, s: &SiklusMl, catatan_kurva: Vec<Peringatan>) -> KonteksProyeksi {
    let mut k = f.konteks(s);
    k.peringatan.extend(catatan_kurva);
    k
}

/// A forecast row of `forecast_ringkas`: the curve, metrics and how old its data is.
fn forecast_ringkas_json(f: &ForecastTerbit, s: &SiklusMl, hari_ini: NaiveDate) -> Value {
    let (kurva, catatan) = kurva_aman(f);
    let mut v = forecast_json(f, kurva);
    let mut k = konteks_forecast(f, s, catatan);
    k.lengkapi(Asal::SiklusMl, hari_ini, &[], f.harga_terakhir);
    let lengkap = k.json_ringkas();
    if let Some(m) = v.as_object_mut() {
        for kunci in ["cutoff_data", "umur_data_hari", "data_basi", "peringatan"] {
            if let Some(isi) = lengkap.get(kunci) {
                m.insert(kunci.into(), isi.clone());
            }
        }
    }
    v
}

/// Map layer of one region: per window one commodity whose published price moved, the largest rise above 5% first and
/// otherwise the largest move either way. Real prices, not forecasts: most forecasts hold the last price, so a map of
/// them would call a volatile region stable.
fn perubahan_wilayah(milik: &[&PerubahanHarga]) -> Vec<Value> {
    let mut per: BTreeMap<i32, Vec<&PerubahanHarga>> = BTreeMap::new();
    for p in milik {
        per.entry(p.jendela_hari).or_default().push(p);
    }
    let urutan = |p: &PerubahanHarga| {
        let naik = matches!(spasial::kelas_perubahan_harga(Some(p.perubahan_pct)), "defisit" | "waspada");
        (naik, p.perubahan_pct.abs())
    };
    per.into_iter()
        .filter_map(|(jendela, mut isi)| {
            isi.sort_by(|a, b| {
                let ((na, da), (nb, db)) = (urutan(a), urutan(b));
                nb.cmp(&na).then_with(|| db.total_cmp(&da)).then_with(|| a.komoditas_kode.cmp(&b.komoditas_kode))
            });
            let p = isi.first()?;
            let bergerak = p.perubahan_pct != 0.0;
            Some(json!({
                "jendela_hari": jendela, "sejak": p.sejak, "perubahan_pct": p.perubahan_pct,
                "status": spasial::kelas_perubahan_harga(Some(p.perubahan_pct)),
                "komoditas_kode": bergerak.then_some(&p.komoditas_kode),
                "komoditas_nama": bergerak.then_some(&p.komoditas_nama),
                "jumlah_komoditas": isi.len(),
            }))
        })
        .collect()
}

fn forecast_json(f: &ForecastTerbit, kurva: Vec<Value>) -> Value {
    let horizon: Vec<i64> = kurva.iter().filter_map(|t| t["horizon"].as_i64()).collect();
    json!({
        "komoditas_kode": f.komoditas_kode,
        "komoditas_nama": f.komoditas_nama,
        "kabupaten_kode": f.kabupaten_kode,
        "harga_terakhir": f.harga_terakhir,
        "tanggal_terakhir": f.tanggal_terakhir,
        "satuan": f.satuan.as_deref().unwrap_or(""),
        "kurva": kurva,
        "model": {
            "nama": f.model_nama,
            "adalah_baseline": f.is_baseline(),
            "fallback": f.is_fallback,
            "alasan": f.alasan,
            "n_kandidat": f.n_kandidat,
        },
        "metrik": {
            "mape": f.mape.map(|v| bulat(v, 2)),
            "rmse": f.rmse.map(|v| bulat(v, 2)),
            "baseline": f.mape_baseline.map(|_| "naive"),
            "mape_baseline": f.mape_baseline.map(|v| bulat(v, 2)),
            "mengalahkan_baseline":
                f.mape.zip(f.mape_baseline).map(|(m, b)| !f.is_baseline() && m < b),
            "evaluasi": f.mape.map(|_| "uji_mundur"),
            "horizon": horizon,
        },
    })
}

fn penjelasan<'a>(xai: &'a [Value], target: &str, wilayah: &str, komoditas: Option<&str>) -> Option<&'a Value> {
    xai.iter().find(|x| {
        x["target"] == target && x["wilayah_kode"] == wilayah && x["komoditas_kode"].as_str() == komoditas
    })
}

/// The worker stores 0.5 as a stand-in while the classifier has no verdict; that is not a probability to show.
fn probabilitas(s: &Value) -> Value {
    if s["layak"] == true { s["probabilitas"].clone() } else { Value::Null }
}

fn inflasi_wilayah(s: &Value, xai: &[Value]) -> Value {
    let kode = s["wilayah_kode"].as_str().unwrap_or_default();
    let target = s["target"].as_str();
    let nilai3 = json!({ "yoy": null, "mtm": null, "ytd": null });
    let mut aktual = nilai3.clone();
    aktual["periode"] = Value::Null;
    json!({
        "wilayah_kode": kode,
        "tingkat": tingkat(kode),
        "periode": s["periode"],
        "kelas": s["kelas"],
        "layak": s["layak"],
        "kelayakan": kelayakan(s["layak"].as_bool()),
        "alasan_kelayakan": s["alasan"],
        "probabilitas": probabilitas(s),
        "skor_tekanan": s["skor_tekanan"],
        "siklus": s["siklus"].as_str().unwrap_or(""),
        "target": target,
        "label_target": label_target(target),
        "bukan_inflasi_resmi": target != Some("RESMI_BPS"),
        "proyeksi": atau(&s["proyeksi"], nilai3),
        "aktual": atau(&s["aktual"], aktual),
        "penyumbang": atau(&s["penyumbang"], json!([])),
        "kalibrasi": atau(&s["kalibrasi"], json!({ "metode": null, "brier": null })),
        "penjelasan": penjelasan(xai, "inflasi", kode, None),
    })
}

/// Region code of the whole province.
const PROVINSI: &str = "11";
/// Window of the price pressure per region.
const JENDELA_TEKANAN: i32 = 30;

/// Food price index change of one region over [`JENDELA_TEKANAN`] days and what each commodity adds to it (points):
/// real published prices weighted by the assumed CPI weights. `None` when nothing could be compared.
fn tekanan_harga(milik: &[&PerubahanHarga]) -> Option<(Value, Value)> {
    let isi: Vec<(&PerubahanHarga, f64)> = milik
        .iter()
        .filter(|p| p.jendela_hari == JENDELA_TEKANAN && p.perubahan_pct.is_finite())
        .map(|p| (*p, spasial::pemerataan::bobot_ihk(&p.komoditas_kode)))
        .collect();
    let total: f64 = isi.iter().map(|(_, w)| w).sum();
    if total <= 0.0 {
        return None;
    }
    let bulat = |v: f64| (v * 100.0).round() / 100.0;
    let mut andil: Vec<(&PerubahanHarga, f64)> =
        isi.iter().map(|(p, w)| (*p, w * p.perubahan_pct / total)).collect();
    let indeks: f64 = andil.iter().map(|(_, a)| a).sum();
    andil.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()).then_with(|| a.0.komoditas_kode.cmp(&b.0.komoditas_kode)));
    let penyumbang: Vec<Value> = andil
        .iter()
        .filter(|(_, a)| bulat(*a) != 0.0)
        .map(|(p, a)| json!({ "komoditas_kode": p.komoditas_kode, "nama": p.komoditas_nama, "andil": bulat(*a) }))
        .collect();
    let ringkas = json!({
        "perubahan_pct": bulat(indeks), "jendela_hari": JENDELA_TEKANAN,
        "sejak": isi.iter().map(|(p, _)| p.sejak).min(), "jumlah_komoditas": isi.len(),
        "status": spasial::kelas_perubahan_harga(Some(indeks)),
    });
    Some((ringkas, json!(penyumbang)))
}

/// Mean change per commodity over the regencies: the prices of the province.
fn perubahan_provinsi(semua: &[PerubahanHarga]) -> Vec<PerubahanHarga> {
    let mut per: BTreeMap<&str, Vec<&PerubahanHarga>> = BTreeMap::new();
    for p in semua.iter().filter(|p| p.jendela_hari == JENDELA_TEKANAN && p.perubahan_pct.is_finite()) {
        per.entry(p.komoditas_kode.as_str()).or_default().push(p);
    }
    per.into_values()
        .filter_map(|isi| {
            let rata = isi.iter().map(|p| p.perubahan_pct).sum::<f64>() / isi.len() as f64;
            Some(PerubahanHarga { kabupaten_kode: PROVINSI.into(), perubahan_pct: rata, ..(*isi.first()?).clone() })
        })
        .collect()
}

/// Fill what the cycle leaves empty with facts: the newest BPS inflation of the region and its price pressure.
fn lengkapi_tekanan(w: &mut Value, bps: Option<&InflasiBps>, harga: &[&PerubahanHarga]) {
    if let Some(i) = bps
        && w["aktual"]["mtm"].is_null()
    {
        w["aktual"] = json!({ "periode": i.periode, "mtm": i.mtm, "yoy": i.yoy, "ytd": i.ytd });
        w["target"] = json!("RESMI_BPS");
        w["label_target"] = json!(label_target(Some("RESMI_BPS")));
        w["bukan_inflasi_resmi"] = json!(false);
    }
    w["tekanan_harga"] = Value::Null;
    if let Some((ringkas, penyumbang)) = tekanan_harga(harga) {
        w["tekanan_harga"] = ringkas;
        if w["penyumbang"].as_array().is_none_or(Vec::is_empty) {
            w["penyumbang"] = penyumbang;
        }
    }
}

struct Perakit<'a> {
    ops: PgMlTerbitOps,
    req: &'a Permintaan,
    siklus: Result<SiklusMl, &'static str>,
    cakupan: CakupanPeran,
}

impl Perakit<'_> {
    /// Metadata of an available block, or the finished JSON of an unavailable one.
    fn gerbang(&self, izin: &str, kosong: Value) -> Result<(&SiklusMl, Map<String, Value>), Value> {
        let alasan = if self.req.boleh(izin) {
            match &self.siklus {
                Ok(s) => return Ok((s, self.meta(s))),
                Err(alasan) => *alasan,
            }
        } else {
            TANPA_IZIN
        };
        let mut v = kosong;
        v["tersedia"] = json!(false);
        v["alasan"] = json!(alasan);
        Err(v)
    }

    fn meta(&self, s: &SiklusMl) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("tersedia".into(), json!(true));
        m.insert("sumber_data".into(), json!("DATASAFE"));
        m.insert("cycle_id".into(), json!(s.cycle_id));
        m.insert("cycle_timestamp".into(), json!(waktu(s.cycle_timestamp)));
        m
    }

    /// Rows without a region belong to the whole province, so only people with full scope see them.
    fn boleh_wilayah(&self, kode: &str) -> bool {
        self.cakupan.semua || (!kode.is_empty() && self.cakupan.kabupaten_kode.as_deref() == Some(kode))
    }

    async fn susun(&self, blok: Blok) -> Result<Value, KernelError> {
        match blok {
            Blok::Inflasi => self.inflasi().await,
            Blok::ForecastRingkas => self.forecast_ringkas().await,
            Blok::Forecast => self.forecast().await,
            Blok::Model => Ok(self.model()),
            Blok::Ews => self.ews(MAKS_SINYAL).await,
            Blok::EwsRingkas => self.ews(MAKS_SINYAL_RINGKAS).await,
            Blok::Wilayah => self.wilayah().await,
            Blok::Kesegaran => self.kesegaran().await,
            Blok::Makro => self.makro().await,
        }
    }

    async fn inflasi(&self) -> Result<Value, KernelError> {
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, json!({ "wilayah": [] })) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let filter = self.req.query("kabupaten_kode");
        let xai = self.ops.blok(&s.cycle_id, BlokSiklus::Penjelasan).await?;
        let cutoff = s.data_cutoff.unwrap_or_else(hari_ini_wib);
        let bps = self.ops.inflasi_bps(cutoff).await?;
        let mut perubahan = self.ops.perubahan_harga(cutoff).await?;
        perubahan.extend(perubahan_provinsi(&perubahan));
        let mut baris = self.ops.blok(&s.cycle_id, BlokSiklus::Inflasi).await?;
        if !baris.is_empty() && baris.iter().all(|w| w["wilayah_kode"] != PROVINSI) {
            baris.insert(0, json!({ "wilayah_kode": PROVINSI, "target": s.target_inflasi, "layak": false }));
        }
        let wilayah: Vec<Value> = baris
            .iter()
            .filter(|w| {
                let kode = w["wilayah_kode"].as_str().unwrap_or_default();
                self.boleh_wilayah(kode) && filter.is_none_or(|f| f == kode)
            })
            .map(|w| {
                let mut v = inflasi_wilayah(w, &xai);
                let kode = w["wilayah_kode"].as_str().unwrap_or_default();
                let harga: Vec<&PerubahanHarga> = perubahan.iter().filter(|p| p.kabupaten_kode == kode).collect();
                lengkapi_tekanan(&mut v, bps.get(kode), &harga);
                v
            })
            .collect();
        let klasifikasi = &s.model_metrics["klasifikasi"];
        let mut v = Value::Object(meta);
        v["target"] = json!(s.target_inflasi);
        v["label_target"] = json!(label_target(s.target_inflasi.as_deref()));
        v["bukan_inflasi_resmi"] = json!(
            s.target_inflasi.as_deref() != Some("RESMI_BPS") || wilayah.iter().any(|w| w["bukan_inflasi_resmi"] == true)
        );
        v["kelayakan"] = json!(kelayakan(klasifikasi["layak"].as_bool()));
        v["alasan_kelayakan"] = klasifikasi["alasan"].clone();
        if wilayah.is_empty() {
            v["tersedia"] = json!(false);
            v["alasan"] = json!(if filter.is_some() { WILAYAH_TANPA_DATA } else { TIDAK_ADA_DATA });
        }
        v["wilayah"] = json!(wilayah);
        Ok(v)
    }

    fn wilayah_tersedia(&self, forecast: &[ForecastTerbit]) -> Vec<String> {
        let mut w: Vec<String> =
            forecast.iter().map(|f| f.kabupaten_kode.clone()).filter(|k| self.boleh_wilayah(k)).collect();
        w.sort_unstable();
        w.dedup();
        w
    }

    async fn forecast_ringkas(&self) -> Result<Value, KernelError> {
        let kosong = json!({ "kabupaten_kode": null, "wilayah_tersedia": [], "items": [] });
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, kosong) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let kab = if self.req.rute.starts_with("/v1/prediksi") {
            Some(self.req.query("kabupaten").unwrap_or(KABUPATEN_BAWAAN))
        } else {
            self.req.query("kabupaten_kode")
        };
        let semua = self.ops.forecast(&s.cycle_id, None, self.req.query("komoditas_kode")).await?;
        let mut v = Value::Object(meta);
        v["kabupaten_kode"] = json!(kab);
        v["wilayah_tersedia"] = json!(self.wilayah_tersedia(&semua));
        let hari_ini = hari_ini_wib();
        let items: Vec<Value> = semua
            .iter()
            .filter(|f| self.boleh_wilayah(&f.kabupaten_kode) && kab.is_none_or(|k| k == f.kabupaten_kode))
            .map(|f| forecast_ringkas_json(f, s, hari_ini))
            .collect();
        if items.is_empty() {
            v["tersedia"] = json!(false);
            v["alasan"] = json!(match kab {
                Some(k) if !self.boleh_wilayah(k) => LUAR_CAKUPAN,
                _ if semua.is_empty() => TIDAK_ADA_DATA,
                _ => WILAYAH_TANPA_DATA,
            });
        }
        v["items"] = json!(items);
        Ok(v)
    }

    async fn forecast(&self) -> Result<Value, KernelError> {
        let kom = self.req.akhir.as_str();
        let kab = self.req.query("kabupaten").unwrap_or(KABUPATEN_BAWAAN);
        let kosong = json!({ "komoditas_kode": kom, "kabupaten_kode": kab, "wilayah_tersedia": [], "item": null });
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, kosong) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let semua = self.ops.forecast(&s.cycle_id, None, Some(kom)).await?;
        let wilayah = self.wilayah_tersedia(&semua);
        let mut v = Value::Object(meta);
        v["komoditas_kode"] = json!(kom);
        v["kabupaten_kode"] = json!(kab);
        v["wilayah_tersedia"] = json!(wilayah);
        v["item"] = Value::Null;
        let alasan = if !self.boleh_wilayah(kab) {
            LUAR_CAKUPAN
        } else if let Some(f) = semua.iter().find(|f| f.kabupaten_kode == kab) {
            let xai = self.ops.blok(&s.cycle_id, BlokSiklus::Penjelasan).await?;
            let hari_ini = hari_ini_wib();
            let (kurva, catatan) = kurva_aman(f);
            let mut item = forecast_json(f, kurva);
            item["riwayat"] =
                f.riwayat.iter().map(|r| json!({ "tanggal": r.tanggal, "nilai": r.harga })).collect();
            item["penjelasan"] = json!(penjelasan(&xai, "forecast", kab, Some(&f.komoditas_kode)));
            let mut k = konteks_forecast(f, s, catatan);
            if k.seri_crawler.is_empty() || k.seri_lapangan.is_empty() {
                let (crawler, lapangan) = self.ops.seri_observasi(&f.komoditas_kode, kab, hari_ini).await?;
                if k.seri_crawler.is_empty() {
                    k.seri_crawler = crawler;
                }
                if k.seri_lapangan.is_empty() {
                    k.seri_lapangan = lapangan;
                }
            }
            k.kabupaten_tersedia = wilayah;
            let faktor = self.ops.faktor_forecast(&s.cycle_id, kab, &f.komoditas_kode).await?;
            k.lengkapi(Asal::SiklusMl, hari_ini, &faktor, f.harga_terakhir);
            if let Some(m) = item.as_object_mut() {
                m.extend(k.json_lengkap());
            }
            v["item"] = item;
            return Ok(v);
        } else {
            WILAYAH_TANPA_DATA
        };
        v["tersedia"] = json!(false);
        v["alasan"] = json!(alasan);
        Ok(v)
    }

    fn model(&self) -> Value {
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, json!({ "klasifikasi": null, "regresi": null })) {
            Ok(v) => v,
            Err(v) => return v,
        };
        let mut v = Value::Object(meta);
        v["status"] = json!(s.status);
        v["target_inflasi"] = json!(s.target_inflasi);
        v["label_target"] = json!(label_target(s.target_inflasi.as_deref()));
        let metrik = metrik_model(&s.model_metrics);
        if metrik["klasifikasi"].is_null() && metrik["regresi"].is_null() {
            v["tersedia"] = json!(false);
            v["alasan"] = json!(TIDAK_ADA_DATA);
        }
        v["klasifikasi"] = metrik["klasifikasi"].clone();
        v["regresi"] = metrik["regresi"].clone();
        v
    }

    async fn ews(&self, maks: usize) -> Result<Value, KernelError> {
        let kosong = json!({ "ringkasan": ringkasan_sinyal(std::iter::empty()), "sinyal": [], "terpotong": false });
        let (s, meta) = match self.gerbang(IZIN_EWS, kosong) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let filter = self.req.query("kabupaten_kode");
        let alert = (self.req.rute == "/v1/ews/{id}").then_some(self.req.akhir.as_str());
        let sinyal: Vec<Value> = self
            .ops
            .blok(&s.cycle_id, BlokSiklus::Sinyal)
            .await?
            .into_iter()
            .filter(|x| {
                let kab = x["kabupaten_kode"].as_str().unwrap_or_default();
                x["aktif"] == true
                    && self.boleh_wilayah(kab)
                    && filter.is_none_or(|f| f == kab)
                    && alert.is_none_or(|a| x["alert"]["id"] == a || x["alert"]["kode"] == a)
            })
            .collect();
        let mut v = Value::Object(meta);
        v["ringkasan"] = ringkasan_sinyal(sinyal.iter());
        v["terpotong"] = json!(sinyal.len() > maks);
        v["sinyal"] = sinyal.iter().take(maks).map(sinyal_json).collect();
        Ok(v)
    }

    async fn wilayah(&self) -> Result<Value, KernelError> {
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, json!({ "items": [] })) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let forecast = self.ops.forecast(&s.cycle_id, None, None).await?;
        let cutoff = s.data_cutoff.unwrap_or_else(hari_ini_wib);
        let perubahan = self.ops.perubahan_harga(cutoff).await?;
        let inflasi = self.ops.blok(&s.cycle_id, BlokSiklus::Inflasi).await?;
        let klaster = self.ops.blok(&s.cycle_id, BlokSiklus::Klaster).await?;
        let sinyal = self.ops.blok(&s.cycle_id, BlokSiklus::Sinyal).await?;

        let mut per: BTreeMap<String, Value> = BTreeMap::new();
        let mut ambil = |kode: &str, kunci: &str, isi: Value| {
            if self.boleh_wilayah(kode) {
                per.entry(kode.to_string()).or_insert_with(|| {
                    json!({
                        "wilayah_kode": kode, "tingkat": tingkat(kode), "komoditas_forecast": [], "perubahan": [], "inflasi": null,
                        "klaster": null, "sinyal_aktif": ringkasan_sinyal(std::iter::empty()),
                    })
                })[kunci] = isi;
            }
        };
        for kode in self.wilayah_tersedia(&forecast) {
            let milik: Vec<&ForecastTerbit> = forecast.iter().filter(|f| f.kabupaten_kode == kode).collect();
            let mut komoditas: Vec<&str> = milik.iter().map(|f| f.komoditas_kode.as_str()).collect();
            komoditas.sort_unstable();
            ambil(&kode, "komoditas_forecast", json!(komoditas));
        }
        let mut harga: BTreeMap<&str, Vec<&PerubahanHarga>> = BTreeMap::new();
        for p in &perubahan {
            harga.entry(p.kabupaten_kode.as_str()).or_default().push(p);
        }
        for (kode, milik) in harga {
            ambil(kode, "perubahan", json!(perubahan_wilayah(&milik)));
        }
        for i in &inflasi {
            let target = i["target"].as_str();
            let ringkas = json!({
                "kelas": i["kelas"], "kelayakan": kelayakan(i["layak"].as_bool()), "probabilitas": probabilitas(i),
                "skor_tekanan": i["skor_tekanan"], "siklus": i["siklus"].as_str().unwrap_or(""), "target": target,
                "label_target": label_target(target),
            });
            ambil(i["wilayah_kode"].as_str().unwrap_or_default(), "inflasi", ringkas);
        }
        for k in &klaster {
            ambil(k["wilayah_kode"].as_str().unwrap_or_default(), "klaster", k.clone());
        }
        let mut aktif: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
        for x in sinyal.iter().filter(|x| x["aktif"] == true) {
            if let Some(kode) = x["kabupaten_kode"].as_str() {
                aktif.entry(kode).or_default().push(x);
            }
        }
        for (kode, milik) in aktif {
            ambil(kode, "sinyal_aktif", ringkasan_sinyal(milik.into_iter()));
        }
        let mut v = Value::Object(meta);
        if per.is_empty() {
            v["tersedia"] = json!(false);
            v["alasan"] = json!(TIDAK_ADA_DATA);
        }
        v["items"] = per.into_values().collect();
        Ok(v)
    }

    /// Freshness does not need a cycle: it describes the crawler.
    async fn kesegaran(&self) -> Result<Value, KernelError> {
        if !self.req.boleh(IZIN_SUMBER) {
            return Ok(json!({ "tersedia": false, "alasan": TANPA_IZIN, "sumber": [], "sinyal_sumber": [] }));
        }
        let sumber = self.ops.kesegaran().await?;
        let (siklus, alasan) = match &self.siklus {
            Ok(s) => (Some(s), None),
            Err(a) => (None, Some(*a)),
        };
        let sinyal = match siklus {
            Some(s) => self.ops.blok(&s.cycle_id, BlokSiklus::Sinyal).await?,
            None => Vec::new(),
        };
        Ok(susun_kesegaran(sumber, siklus, alasan, &sinyal, Utc::now()))
    }

    async fn makro(&self) -> Result<Value, KernelError> {
        let (s, meta) = match self.gerbang(IZIN_PREDIKSI, json!({ "items": [] })) {
            Ok(v) => v,
            Err(v) => return Ok(v),
        };
        let items: Vec<Value> = self
            .ops
            .blok(&s.cycle_id, BlokSiklus::Makro)
            .await?
            .into_iter()
            .filter(|m| self.boleh_wilayah(m["wilayah_kode"].as_str().unwrap_or_default()))
            .collect();
        let mut v = Value::Object(meta);
        if items.is_empty() {
            v["tersedia"] = json!(false);
            v["alasan"] = json!(TIDAK_ADA_DATA);
        }
        v["items"] = json!(items);
        Ok(v)
    }
}

fn kunci_blok(b: Blok) -> &'static str {
    match b {
        Blok::Inflasi => "inflasi",
        Blok::ForecastRingkas => "forecast_ringkas",
        Blok::Forecast => "forecast",
        Blok::Model => "model",
        Blok::Ews | Blok::EwsRingkas => "ews",
        Blok::Wilayah => "wilayah",
        Blok::Kesegaran => "kesegaran",
        Blok::Makro => "makro",
    }
}

/// Cycle requested with `?cycle_id=`, else the newest finished one; `Err` carries the reason shown to the user.
async fn pilih_siklus(ops: &PgMlTerbitOps, id: Option<&str>) -> Result<Result<SiklusMl, &'static str>, KernelError> {
    let Some(id) = id else {
        return Ok(ops.siklus_terbaru().await?.ok_or(BELUM_ADA_SIKLUS));
    };
    if !cycle_id_valid(id) {
        return Ok(Err(CYCLE_ID_TIDAK_VALID));
    }
    Ok(match ops.siklus(id).await? {
        Some(s) if s.is_final() => Ok(s),
        Some(_) => Err(SIKLUS_BELUM_FINAL),
        None => Err(SIKLUS_TIDAK_DITEMUKAN),
    })
}

fn mati(alasan: &str) -> Value {
    json!({ "tersedia": false, "alasan": alasan, "data_utama": "POSTGRES" })
}

async fn rakit(deps: &G1LiveDeps, req: &Permintaan) -> Result<Value, KernelError> {
    let blok = blok_untuk(&req.rute);
    let Some(ops) = deps.ops_11_16.as_ref().map(|o| o.ml_terbit()) else {
        return Ok(mati(TIDAK_DIKONFIGURASI));
    };
    let user = req.principal.as_ref().and_then(|p| Uuid::parse_str(&p.user_id).ok());
    let cakupan = match (&deps.secondary, user) {
        (Some(secondary), Some(user)) => secondary.load_cakupan_from_db(user).await?,
        _ => CakupanPeran::closed(),
    };
    let siklus = pilih_siklus(&ops, req.query("cycle_id")).await?;
    let mut v = match &siklus {
        Ok(s) => json!({ "tersedia": true, "data_utama": "DATASAFE", "siklus": siklus_ringkas(s) }),
        Err(alasan) => mati(alasan),
    };
    let perakit = Perakit { ops, req, siklus, cakupan };
    for b in blok {
        v[kunci_blok(*b)] = perakit.susun(*b).await?;
    }
    Ok(v)
}

/// The `ml` attachment of one GET response. A failure here never fails the page: the block says what happened.
pub async fn lampiran(deps: Option<&G1LiveDeps>, req: &Permintaan) -> Value {
    let Some(deps) = deps else {
        return mati(TIDAK_DIKONFIGURASI);
    };
    match tokio::time::timeout(ANGGARAN, rakit(deps, req)).await {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => {
            tracing::warn!(rute = %req.rute, error = %e, "hasil ML tidak dapat dibaca");
            mati(PENYIMPANAN_TIDAK_TERSEDIA)
        }
        Err(_) => {
            tracing::warn!(rute = %req.rute, "hasil ML terlalu lambat dibaca");
            mati(PENYIMPANAN_LAMBAT)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_ids_have_one_exact_form() {
        assert!(cycle_id_valid("C20261221T15Z"));
        for buruk in ["", "C20261221T15", "c20261221T15Z", "C20261221T15Z-SHADOW", "C2026122aT15Z", "C20261221T1éZ"] {
            assert!(!cycle_id_valid(buruk), "{buruk}");
        }
    }

    #[test]
    fn only_known_pages_get_blocks() {
        assert_eq!(blok_untuk("/v1/prediksi/{kode}"), [Blok::Forecast]);
        assert_eq!(blok_untuk("/v1/dashboard/operasional/ringkasan"), [Blok::ForecastRingkas, Blok::EwsRingkas]);
        assert!(blok_untuk("/v1/harga").is_empty());
    }

    #[test]
    fn an_unproven_classifier_shows_no_probability() {
        let belum = json!({ "wilayah_kode": "1171", "layak": false, "probabilitas": 0.5, "target": "INDEKS_PANGAN" });
        let w = inflasi_wilayah(&belum, &[]);
        assert_eq!((&w["probabilitas"], &w["kelayakan"]), (&Value::Null, &json!("TIDAK_LAYAK")));
        assert_eq!((&w["proyeksi"]["yoy"], &w["bukan_inflasi_resmi"]), (&Value::Null, &json!(true)));
        let siap = json!({ "wilayah_kode": "11", "layak": true, "probabilitas": 0.7, "target": "RESMI_BPS" });
        assert_eq!(inflasi_wilayah(&siap, &[])["probabilitas"], 0.7);
    }

    fn siklus_uji() -> SiklusMl {
        serde_json::from_value(json!({
            "cycle_id": "C20261222T01Z", "cycle_timestamp": "2026-12-22T01:19:51Z", "data_cutoff": "2026-12-22",
            "duration_ms": 10, "status": "BERHASIL", "pesan": "", "versi_kode": "0.3.0", "target_inflasi": null,
            "jumlah": {}, "source_freshness": [], "model_metrics": {},
        }))
        .unwrap()
    }

    #[test]
    fn price_pressure_adds_up_and_official_inflation_fills_the_gap() {
        let p = |kab: &str, kode: &str, perubahan_pct: f64| PerubahanHarga {
            kabupaten_kode: kab.into(),
            komoditas_kode: kode.into(),
            komoditas_nama: kode.into(),
            jendela_hari: 30,
            sejak: NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
            tanggal: NaiveDate::from_ymd_opt(2026, 11, 23).unwrap(),
            perubahan_pct,
        };
        let isi = [p("1171", "BRS-MED", 0.0), p("1171", "CBM-KRT", -10.0), p("1171", "BWM", 20.0)];
        let kosong = inflasi_wilayah(&json!({ "wilayah_kode": "1171", "layak": false, "target": "INDEKS_PANGAN" }), &[]);
        let bps = InflasiBps {
            periode: NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            mtm: -0.3,
            yoy: Some(4.58),
            ytd: None,
        };
        let mut w = kosong.clone();
        lengkapi_tekanan(&mut w, Some(&bps), &isi.iter().collect::<Vec<_>>());
        assert_eq!((&w["aktual"]["mtm"], &w["bukan_inflasi_resmi"]), (&json!(-0.3), &json!(false)));
        let andil: Vec<f64> = w["penyumbang"].as_array().unwrap().iter().map(|x| x["andil"].as_f64().unwrap()).collect();
        // An unchanged price is no contributor; the others add up to the index.
        assert_eq!(andil.len(), 2);
        let indeks = w["tekanan_harga"]["perubahan_pct"].as_f64().unwrap();
        assert!((andil.iter().sum::<f64>() - indeks).abs() < 0.011, "{andil:?} {indeks}");

        // Without BPS inflation the region is never called official, and without prices there is no pressure.
        let mut w = kosong;
        lengkapi_tekanan(&mut w, None, &[]);
        assert!(w["tekanan_harga"].is_null() && w["aktual"]["mtm"].is_null());
        assert_eq!(w["bukan_inflasi_resmi"], true);

        let rata = perubahan_provinsi(&[p("1171", "BWM", 20.0), p("1106", "BWM", 10.0)]);
        assert_eq!((rata.len(), rata[0].kabupaten_kode.as_str(), rata[0].perubahan_pct), (1, "11", 15.0));
    }

    #[test]
    fn a_region_shows_its_largest_rise_and_otherwise_its_largest_move() {
        let p = |kode: &str, jendela_hari: i32, perubahan_pct: f64| PerubahanHarga {
            kabupaten_kode: "1171".into(),
            komoditas_kode: kode.into(),
            komoditas_nama: kode.into(),
            jendela_hari,
            sejak: NaiveDate::from_ymd_opt(2026, 11, 22).unwrap(),
            tanggal: NaiveDate::from_ymd_opt(2026, 11, 22).unwrap(),
            perubahan_pct,
        };
        let isi = [
            p("BRS-MED", 7, 0.0),
            p("CBM-KRT", 7, 0.0),
            p("BWM", 14, 3.0),
            p("CBM-KRT", 14, -8.0),
            p("BWM", 30, 12.5),
            p("CBM-KRT", 30, -30.0),
        ];
        let v = perubahan_wilayah(&isi.iter().collect::<Vec<_>>());
        assert_eq!(v.len(), 3);
        // Nothing moved in 7 days: no commodity is named as the driver.
        assert_eq!((&v[0]["status"], &v[0]["komoditas_kode"]), (&json!("normal"), &Value::Null));
        assert_eq!((&v[1]["status"], &v[1]["komoditas_kode"]), (&json!("surplus"), &json!("CBM-KRT")));
        // A rise that needs attention is not hidden behind a larger fall.
        assert_eq!((&v[2]["status"], &v[2]["komoditas_kode"]), (&json!("defisit"), &json!("BWM")));
        assert_eq!((&v[2]["perubahan_pct"], &v[2]["jendela_hari"]), (&json!(12.5), &json!(30)));
        assert_eq!((&v[2]["jumlah_komoditas"], &v[2]["sejak"]), (&json!(2), &json!("2026-11-22")));
        assert!(perubahan_wilayah(&[]).is_empty());
    }

    fn forecast_uji(cutoff: &str, kurva: Value) -> ForecastTerbit {
        serde_json::from_value(json!({
            "komoditas_kode": "CBM-KRT", "komoditas_nama": "Cabai merah keriting", "kabupaten_kode": "1171",
            "kabupaten_nama": "KOTA BANDA ACEH", "harga_terakhir": 60_000.0, "tanggal_terakhir": cutoff,
            "satuan": "Rp/kg", "model_nama": "holt", "model_versi": "0.3.0", "is_fallback": false, "alasan": null,
            "n_kandidat": 3, "mape": 3.0, "rmse": 900.0, "mape_baseline": 4.0, "psi": null, "riwayat": [],
            "kurva": kurva, "cutoff_data": cutoff,
        }))
        .unwrap()
    }

    #[test]
    fn a_published_curve_is_cleaned_and_says_how_old_it_is() {
        let hari_ini = NaiveDate::from_ymd_opt(2026, 12, 22).unwrap();
        let kurva = json!([
            { "horizon": 1, "tanggal": "2026-12-22", "p10": 62_000.0, "p50": 61_000.0, "p90": 59_000.0 },
            { "horizon": 2, "tanggal": "2026-12-23", "p10": 1.0, "p50": -3.0, "p90": 2.0 },
            { "horizon": 30, "tanggal": "2027-01-20", "p10": null, "p50": null, "p90": null },
        ]);
        let segar =
            forecast_ringkas_json(&forecast_uji("2026-12-21", kurva.clone()), &siklus_uji(), hari_ini);
        assert_eq!(segar["kurva"].as_array().map(Vec::len), Some(2));
        let titik = &segar["kurva"][0];
        assert_eq!(
            (&titik["tanggal"], &titik["p10"], &titik["p90"]),
            (&json!("2026-12-22"), &json!(59_000.0), &json!(62_000.0))
        );
        assert_eq!(segar["metrik"]["horizon"], json!([1, 30]));
        assert_eq!(
            (&segar["cutoff_data"], &segar["umur_data_hari"], &segar["data_basi"]),
            (&json!("2026-12-21"), &json!(1), &json!(false))
        );
        let kode: Vec<&str> =
            segar["peringatan"].as_array().unwrap().iter().filter_map(|p| p["kode"].as_str()).collect();
        assert_eq!(kode, ["NILAI_TIDAK_VALID", "INTERVAL_DIPERBAIKI"]);

        let basi = forecast_ringkas_json(&forecast_uji("2026-11-08", kurva), &siklus_uji(), hari_ini);
        assert_eq!(
            (&basi["umur_data_hari"], &basi["data_basi"], &basi["peringatan"][0]["kode"]),
            (&json!(44), &json!(true), &json!("DATA_BASI"))
        );
        // Older fields stay as they were.
        assert_eq!((&basi["harga_terakhir"], &basi["model"]["nama"]), (&json!(60_000.0), &json!("holt")));
    }

    #[test]
    fn freshness_follows_the_newest_run_and_keeps_the_age_of_the_data() {
        let run = |status: &str, dilewati: bool| json!({ "status": status, "dilewati": dilewati, "pesan": "x" });
        let baris = |run: Value| json!({ "sumber": "S", "dataset": "d", "last_available_date": "2026-12-19", "run_terakhir": run });
        let sekarang: DateTime<Utc> = "2026-12-21T18:00:00Z".parse().unwrap(); // 22 December in WIB
        let v = susun_kesegaran(
            vec![
                baris(run("FRESH", false)),
                baris(run("SKIPPED_DUPLICATE", false)),
                baris(run("STALE_CARRIED_FORWARD", false)),
                baris(run("ERROR", false)),
                baris(run("ERROR", true)),
                baris(Value::Null),
            ],
            None,
            Some(BELUM_ADA_SIKLUS),
            &[],
            sekarang,
        );
        assert_eq!(
            v["ringkasan"],
            json!({ "segar": 2, "basi": 1, "gagal": 1, "dilewati": 1, "belum_ada_run_terjadwal": 1 })
        );
        assert_eq!((&v["sumber"][3]["umur_hari"], &v["sumber"][3]["kategori"]), (&json!(3), &json!("GAGAL")));
        assert_eq!((&v["sumber"][5]["status"], &v["alasan_siklus"]), (&Value::Null, &json!("BELUM_ADA_SIKLUS")));
        assert_eq!(susun_kesegaran(vec![], None, None, &[], sekarang)["tersedia"], false);
    }
}
