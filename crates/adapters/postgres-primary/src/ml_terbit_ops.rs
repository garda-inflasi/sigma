//! Read side of the ML cycles that the worker publishes hourly to PostgreSQL: cycles, forecasts with their last real
//! price, explanations, signals, clusters, macro indicators and the freshness of every crawled dataset.
//!
//! Only finished, live, non-synthetic cycles are visible here. Commodity codes are translated to the codes of the
//! master table (`prediksi::komoditas`), so one code means one product on every screen.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use kernel::KernelError;
use prediksi::komoditas::{kode_siklus, kode_tampilan, nama_di_luar_master};
use prediksi::proyeksi::{BahanProyeksi, Faktor, HargaHarian, SUMBER_SIKLUS, TitikProyeksi};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Cycles trained on real data; `-SHADOW` marks trial runs written before `is_synthetic` existed.
const NYATA: &str = "NOT is_synthetic AND run_origin = 'live' AND cycle_id NOT LIKE '%-SHADOW'";
/// Statuses of a cycle whose results may be read.
const SELESAI: &str = "status IN ('BERHASIL', 'SEBAGIAN')";

fn map_db(ctx: &str, e: sqlx::Error) -> KernelError {
    tracing::error!(context = ctx, error = %e, "postgres query failed");
    KernelError::Internal(format!("kesalahan kueri basis data ({ctx})"))
}

fn baca<T: DeserializeOwned>(ctx: &str, v: Value) -> Result<T, KernelError> {
    serde_json::from_value(v).map_err(|e| {
        tracing::error!(context = ctx, error = %e, "baris hasil ML tidak terbaca");
        KernelError::Internal(format!("baris hasil ML tidak terbaca ({ctx})"))
    })
}

/// Header of one training cycle.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SiklusMl {
    pub cycle_id: String,
    pub cycle_timestamp: DateTime<Utc>,
    pub data_cutoff: Option<NaiveDate>,
    pub duration_ms: Option<i64>,
    pub status: String,
    pub pesan: String,
    pub versi_kode: String,
    pub target_inflasi: Option<String>,
    pub jumlah: Value,
    pub source_freshness: Value,
    pub model_metrics: Value,
}

const KOLOM_SIKLUS: &str = "cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, pesan, versi_kode,
    target_inflasi, jumlah, source_freshness, model_metrics";

impl SiklusMl {
    pub fn is_final(&self) -> bool {
        matches!(self.status.as_str(), "BERHASIL" | "SEBAGIAN")
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TitikKurva {
    pub horizon: i32,
    pub tanggal: NaiveDate,
    pub p10: Option<f64>,
    pub p50: Option<f64>,
    pub p90: Option<f64>,
}

/// One published series. The metrics are `None` when the model could not be tested; the price is `None` for cycles
/// written before `ml_forecast_series` existed, unless the baseline carried it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ForecastTerbit {
    pub komoditas_kode: String,
    #[serde(default)]
    pub komoditas_nama: String,
    pub kabupaten_kode: String,
    pub kabupaten_nama: String,
    pub harga_terakhir: Option<f64>,
    pub tanggal_terakhir: Option<NaiveDate>,
    pub satuan: Option<String>,
    pub model_nama: String,
    pub model_versi: String,
    pub is_fallback: bool,
    pub alasan: Option<String>,
    pub n_kandidat: Option<i32>,
    pub mape: Option<f64>,
    pub rmse: Option<f64>,
    pub mape_baseline: Option<f64>,
    pub psi: Option<f64>,
    pub riwayat: Vec<HargaHarian>,
    pub kurva: Vec<TitikKurva>,
}

/// Name of the published model as shown to users.
pub fn label_model(nama: &str) -> &str {
    match nama {
        "naive" => "Baseline naif (harga terakhir dipertahankan)",
        "seasonal_naive" => "Baseline musiman",
        "holt" => "Holt",
        "holt_winters" => "Holt-Winters",
        lain => lain,
    }
}

fn round_2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl ForecastTerbit {
    pub fn is_baseline(&self) -> bool {
        matches!(self.model_nama.as_str(), "naive" | "seasonal_naive")
    }

    /// `0.2.0 · C20261221T15Z`: the code version and the cycle that produced the numbers.
    pub fn versi(&self, siklus: &SiklusMl) -> String {
        format!("{} · {}", self.model_versi, siklus.cycle_id)
    }

    /// Why the last price was simply carried forward; `None` for a real model.
    pub fn catatan_baseline(&self) -> Option<String> {
        self.is_baseline().then(|| {
            if self.mape.is_some() {
                "Harga terakhir dipertahankan: tidak ada model lain yang lebih akurat pada uji mundur.".into()
            } else {
                "Harga terakhir dipertahankan: riwayat belum cukup untuk menguji model lain.".into()
            }
        })
    }

    /// Projection up to `horizon` days; `None` when that horizon was not published.
    pub fn bahan(&self, siklus: &SiklusMl, horizon: i32, faktor: Vec<Faktor>) -> Option<BahanProyeksi> {
        let jalur: Vec<TitikProyeksi> = self
            .kurva
            .iter()
            .filter(|t| t.horizon <= horizon)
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
        (jalur.last()?.horizon_hari == horizon).then(|| BahanProyeksi {
            komoditas_kode: self.komoditas_kode.clone(),
            komoditas_nama: self.komoditas_nama.clone(),
            kabupaten_kode: self.kabupaten_kode.clone(),
            kabupaten_nama: self.kabupaten_nama.clone(),
            harga_dasar: self.harga_terakhir,
            tanggal_dasar: self.tanggal_terakhir,
            riwayat: self.riwayat.clone(),
            jalur,
            faktor,
            model_nama: label_model(&self.model_nama).into(),
            model_versi: self.versi(siklus),
            mape: self.mape.map(round_2),
            dilatih: siklus.cycle_timestamp.date_naive(),
            sumber: SUMBER_SIKLUS.into(),
            catatan: self.catatan_baseline(),
        })
    }
}

/// Rows of the read-only blocks attached to other pages, already with user-facing commodity codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlokSiklus {
    Inflasi,
    Sinyal,
    Klaster,
    Makro,
    Penjelasan,
}

/// Region names, prices and codes of `value["komoditas_kode"]` go through the shared mapping.
fn tampilkan_kode(v: &mut Value) {
    if let Some(kode) = v.get("komoditas_kode").and_then(Value::as_str) {
        let tampil = kode_tampilan(kode).to_string();
        v["komoditas_kode"] = Value::String(tampil);
    }
}

#[derive(Debug, Clone)]
pub struct PgMlTerbitOps {
    pool: PgPool,
}

impl PgMlTerbitOps {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Newest finished cycle.
    pub async fn siklus_terbaru(&self) -> Result<Option<SiklusMl>, KernelError> {
        sqlx::query_scalar::<_, Value>(&format!(
            "SELECT to_jsonb(t) FROM (
                 SELECT {KOLOM_SIKLUS} FROM ml_training_cycles
                  WHERE {SELESAI} AND {NYATA} ORDER BY cycle_timestamp DESC LIMIT 1) t"
        ))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("siklus_terbaru", e))?
        .map(|v| baca("siklus_terbaru", v))
        .transpose()
    }

    /// One live cycle in any status, so that callers can tell "unknown" from "still running".
    pub async fn siklus(&self, cycle_id: &str) -> Result<Option<SiklusMl>, KernelError> {
        sqlx::query_scalar::<_, Value>(&format!(
            "SELECT to_jsonb(t) FROM (
                 SELECT {KOLOM_SIKLUS} FROM ml_training_cycles
                  WHERE cycle_id = $1 AND {NYATA}) t"
        ))
        .bind(cycle_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("siklus", e))?
        .map(|v| baca("siklus", v))
        .transpose()
    }

    /// One page of live cycles, newest first, and the number of all matching cycles.
    pub async fn daftar_siklus(
        &self,
        status: Option<&[String]>,
        page: i64,
        limit: i64,
    ) -> Result<(Vec<SiklusMl>, i64), KernelError> {
        let filter = format!("{NYATA} AND ($1::text[] IS NULL OR status = ANY($1))");
        let total: i64 =
            sqlx::query_scalar(&format!("SELECT COUNT(*) FROM ml_training_cycles WHERE {filter}"))
                .bind(status)
                .fetch_one(&self.pool)
                .await
                .map_err(|e| map_db("daftar_siklus_total", e))?;
        let items = sqlx::query_scalar::<_, Value>(&format!(
            "SELECT to_jsonb(t) FROM (
                 SELECT {KOLOM_SIKLUS} FROM ml_training_cycles
                  WHERE {filter} ORDER BY cycle_timestamp DESC LIMIT $2 OFFSET $3) t"
        ))
        .bind(status)
        .bind(limit)
        .bind((page - 1) * limit)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("daftar_siklus", e))?
        .into_iter()
        .map(|v| baca("daftar_siklus", v))
        .collect::<Result<_, _>>()?;
        Ok((items, total))
    }

    /// Forecasts of a cycle, optionally of one regency or one user-facing commodity code.
    pub async fn forecast(
        &self,
        cycle_id: &str,
        kabupaten: Option<&str>,
        komoditas: Option<&str>,
    ) -> Result<Vec<ForecastTerbit>, KernelError> {
        let kode = match komoditas.map(kode_siklus) {
            Some(None) => return Ok(Vec::new()),
            Some(kode) => kode,
            None => None,
        };
        let rows = sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(t) FROM (
                 SELECT p.komoditas_kode, p.kode_bps AS kabupaten_kode, COALESCE(kb.nama, p.kode_bps) AS kabupaten_nama,
                        -- The naive model is the last price itself, so it names that price even without its own row.
                        COALESCE(s.harga_terakhir, MAX(p.yhat) FILTER (WHERE p.model_family = 'naive'))
                            AS harga_terakhir,
                        s.tanggal_terakhir, NULLIF(s.satuan, '') AS satuan,
                        p.model_family AS model_nama, MAX(p.model_version) AS model_versi,
                        COALESCE(s.is_fallback, p.model_family = 'naive') AS is_fallback,
                        NULLIF(s.alasan, '') AS alasan, s.n_kandidat, s.mape, s.rmse, s.mape_baseline, s.psi,
                        COALESCE(s.riwayat, '[]'::jsonb) AS riwayat,
                        jsonb_agg(jsonb_build_object(
                            'horizon', p.horizon_hari, 'tanggal', p.periode,
                            'p10', p.yhat_lower, 'p50', p.yhat, 'p90', p.yhat_upper) ORDER BY p.horizon_hari) AS kurva
                   FROM ml_predictions p
                   LEFT JOIN ml_forecast_series s
                     ON s.cycle_id = p.cycle_id AND s.kode_bps = p.kode_bps AND s.komoditas_kode = p.komoditas_kode
                   LEFT JOIN kabupaten kb ON kb.kode = p.kode_bps
                  WHERE p.cycle_id = $1 AND p.task_type = 'FORECAST'
                    AND ($2::text IS NULL OR p.kode_bps = $2)
                    AND ($3::text IS NULL OR p.komoditas_kode = $3)
                  GROUP BY p.komoditas_kode, p.kode_bps, kb.nama, p.model_family,
                           s.cycle_id, s.kode_bps, s.komoditas_kode
                  ORDER BY p.kode_bps, p.komoditas_kode) t",
        )
        .bind(cycle_id)
        .bind(kabupaten)
        .bind(kode)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("forecast_terbit", e))?;
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let nama: HashMap<String, String> = sqlx::query_as("SELECT kode, nama FROM komoditas")
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db("nama_komoditas", e))?
            .into_iter()
            .collect();
        rows.into_iter()
            .map(|mut v| {
                tampilkan_kode(&mut v);
                let mut f: ForecastTerbit = baca("forecast_terbit", v)?;
                f.komoditas_nama = nama_di_luar_master(&f.komoditas_kode)
                    .map(str::to_string)
                    .or_else(|| nama.get(&f.komoditas_kode).cloned())
                    .unwrap_or_else(|| f.komoditas_kode.clone());
                Ok(f)
            })
            .collect()
    }

    /// Factors behind one forecast, in percentage points of the price at the 30-day horizon.
    pub async fn faktor_forecast(
        &self,
        cycle_id: &str,
        kabupaten: &str,
        komoditas: &str,
    ) -> Result<Vec<Faktor>, KernelError> {
        let faktor: Option<Value> = sqlx::query_scalar(
            "SELECT faktor FROM ml_xai_explanations
              WHERE cycle_id = $1 AND target = 'forecast' AND wilayah_kode = $2 AND komoditas_kode = $3
                AND satuan_kontribusi = 'poin_persen_harga'",
        )
        .bind(cycle_id)
        .bind(kabupaten)
        .bind(kode_siklus(komoditas))
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("faktor_forecast", e))?;
        Ok(faktor
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let kontribusi = f["kontribusi"].as_f64().filter(|k| *k != 0.0)?;
                Some(Faktor {
                    nama: f["label"].as_str()?.to_string(),
                    kontribusi: (kontribusi * 10.0).round() / 10.0,
                    detail: "Pengaruh terhadap harga pada horizon 30 hari".into(),
                })
            })
            .collect())
    }

    /// Mean absolute error of published forecasts whose target day has passed, per user-facing commodity code:
    /// `(MAPE, number of compared days)`. Cycles repeat hourly, so each target day and horizon counts once.
    pub async fn mape_realisasi(
        &self,
        siklus: &SiklusMl,
        kabupaten: &str,
    ) -> Result<HashMap<String, (f64, i64)>, KernelError> {
        let rows: Vec<(String, f64, i64)> = sqlx::query_as(
            "SELECT p.komoditas_kode, AVG(ABS(p.yhat - r.harga) / r.harga * 100)::float8, COUNT(*)
               FROM ml_forecast_series s
              CROSS JOIN LATERAL jsonb_to_recordset(s.riwayat) AS r(tanggal date, harga float8)
              CROSS JOIN LATERAL (
                    SELECT DISTINCT ON (x.horizon_hari) x.komoditas_kode, x.yhat
                      FROM ml_predictions x
                     WHERE x.kode_bps = s.kode_bps AND x.komoditas_kode = s.komoditas_kode
                       AND x.periode = r.tanggal AND x.task_type = 'FORECAST'
                       AND NOT x.is_synthetic AND x.run_origin = 'live'
                     ORDER BY x.horizon_hari, x.created_at DESC) p
              WHERE s.cycle_id = $1 AND s.kode_bps = $2 AND r.harga > 0
              GROUP BY p.komoditas_kode",
        )
        .bind(&siklus.cycle_id)
        .bind(kabupaten)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("mape_realisasi_siklus", e))?;
        Ok(rows.into_iter().map(|(kode, mape, n)| (kode_tampilan(&kode).to_string(), (round_2(mape), n))).collect())
    }

    /// Rows of one attached block of a cycle.
    pub async fn blok(&self, cycle_id: &str, blok: BlokSiklus) -> Result<Vec<Value>, KernelError> {
        let (ctx, sql) = match blok {
            BlokSiklus::Inflasi => (
                "blok_inflasi",
                "SELECT wilayah_kode, periode, target, kelas, probabilitas, skor_tekanan, siklus, layak,
                        NULLIF(alasan, '') AS alasan, proyeksi, aktual, penyumbang, kalibrasi
                   FROM ml_inflasi_signals WHERE cycle_id = $1 ORDER BY wilayah_kode",
            ),
            BlokSiklus::Sinyal => (
                "blok_sinyal",
                "SELECT s.sinyal_kunci, s.severity, s.jenis, s.komoditas_kode, s.kabupaten_kode, s.nilai, s.ambang,
                        s.metode, s.judul, s.pesan, s.aktif,
                        CASE WHEN a.id IS NOT NULL THEN
                             jsonb_build_object('id', a.id::text, 'kode', a.kode, 'status', a.status) END AS alert
                   FROM ml_ews_signals s
                   LEFT JOIN ews_sinyal_ml t ON t.sinyal_kunci = s.sinyal_kunci
                   LEFT JOIN ews_alert a ON a.id = t.alert_id
                  WHERE s.cycle_id = $1
                  ORDER BY array_position(ARRAY['KRITIS', 'SIAGA', 'WASPADA'], s.severity::text) NULLS LAST,
                           s.sinyal_kunci",
            ),
            BlokSiklus::Klaster => (
                "blok_klaster",
                "SELECT kode_bps AS wilayah_kode, cluster_id, cluster_label, centroid_distance, silhouette_score,
                        COALESCE((feature_summary->>'volatility_score')::float8, 0) AS volatility_score,
                        COALESCE((feature_summary->>'climate_exposure_score')::float8, 0) AS climate_exposure_score
                   FROM region_clusters WHERE cycle_id = $1 ORDER BY kode_bps",
            ),
            BlokSiklus::Makro => (
                "blok_makro",
                // The newest rows of every domain, so that one long series cannot push out the others.
                "SELECT domain, indikator, NULLIF(wilayah_kode, '') AS wilayah_kode, periode, nilai, satuan,
                        perubahan, sumber, is_carried_forward, last_available_date
                   FROM (SELECT *, ROW_NUMBER() OVER (PARTITION BY domain ORDER BY periode DESC, id) AS urutan
                           FROM ml_macro_indicators WHERE cycle_id = $1) m
                  WHERE urutan <= 200 ORDER BY domain, indikator, wilayah_kode, periode DESC LIMIT 600",
            ),
            BlokSiklus::Penjelasan => (
                "blok_penjelasan",
                "SELECT target, NULLIF(komoditas_kode, '') AS komoditas_kode, wilayah_kode, metode,
                        satuan_kontribusi, faktor, narasi
                   FROM ml_xai_explanations WHERE cycle_id = $1",
            ),
        };
        let mut rows = sqlx::query_scalar::<_, Value>(&format!("SELECT to_jsonb(t) FROM ({sql}) t"))
            .bind(cycle_id)
            .fetch_all(&self.pool)
            .await
            .map_err(|e| map_db(ctx, e))?;
        rows.iter_mut().for_each(tampilkan_kode);
        Ok(rows)
    }

    /// Newest scheduled or manual run, newest backfill and newest run with new data of every crawled dataset,
    /// with the last day of data that a run has stored. A failed or skipped run stores nothing, so it says
    /// nothing about the age of the stored data, and a newer one of those never hides that day.
    pub async fn kesegaran(&self) -> Result<Vec<Value>, KernelError> {
        sqlx::query_scalar::<_, Value>(
            "WITH run AS (
                 SELECT *, pemicu = 'BACKFILL' AS backfill,
                        status = 'FRESH' AND jumlah_baru > 0 AS segar,
                        COALESCE(
                            MAX(last_available_date) FILTER (WHERE status IN ('FRESH', 'SKIPPED_DUPLICATE'))
                                OVER (PARTITION BY sumber, dataset),
                            MAX(crawl_date) FILTER (WHERE status = 'FRESH' AND jumlah_baru > 0)
                                OVER (PARTITION BY sumber, dataset)) AS data_terakhir,
                        ROW_NUMBER() OVER (PARTITION BY sumber, dataset, pemicu = 'BACKFILL'
                                               ORDER BY mulai DESC, created_at DESC) AS urutan,
                        ROW_NUMBER() OVER (PARTITION BY sumber, dataset, status = 'FRESH' AND jumlah_baru > 0
                                               ORDER BY mulai DESC, created_at DESC) AS urutan_segar
                   FROM crawl_runs WHERE crawler <> 'mlv2-shadow-seed'),
             terbaru AS (
                 SELECT sumber, dataset, backfill, data_terakhir, urutan = 1 AS terakhir,
                        segar AND urutan_segar = 1 AS segar_terakhir,
                        jsonb_build_object(
                            'run_id', run_id, 'crawler', crawler, 'crawl_date', crawl_date, 'mulai', mulai,
                            'selesai', selesai, 'status', status, 'jumlah_baru', jumlah_baru,
                            'jumlah_diteruskan', jumlah_diteruskan, 'last_available_date', last_available_date,
                            'pesan', pesan, 'pemicu', pemicu, 's3_prefix', s3_prefix,
                            'dilewati', status = 'SKIPPED' OR pesan LIKE 'DILEWATI:%') AS run
                   FROM run WHERE urutan = 1 OR (segar AND urutan_segar = 1))
             SELECT to_jsonb(t) FROM (
                 SELECT sumber, dataset, MAX(data_terakhir) AS last_available_date,
                        (jsonb_agg(run) FILTER (WHERE terakhir AND NOT backfill))->0 AS run_terakhir,
                        (jsonb_agg(run) FILTER (WHERE terakhir AND backfill))->0 AS backfill_terakhir,
                        (jsonb_agg(run) FILTER (WHERE segar_terakhir))->0 AS run_segar_terakhir
                   FROM terbaru GROUP BY sumber, dataset ORDER BY sumber, dataset) t",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("kesegaran_sumber", e))
    }

    /// Published projection of one commodity, with its factors.
    pub async fn proyeksi(
        &self,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
    ) -> Result<Option<BahanProyeksi>, KernelError> {
        let Some(siklus) = self.siklus_terbaru().await? else {
            return Ok(None);
        };
        let Some(f) = self.forecast(&siklus.cycle_id, Some(kabupaten), Some(komoditas)).await?.pop() else {
            return Ok(None);
        };
        let faktor = self.faktor_forecast(&siklus.cycle_id, kabupaten, komoditas).await?;
        Ok(f.bahan(&siklus, horizon, faktor))
    }

    /// Published models of one regency as read-only registry rows.
    pub async fn model(&self, kabupaten: &str) -> Result<Vec<Value>, KernelError> {
        let Some(siklus) = self.siklus_terbaru().await? else {
            return Ok(Vec::new());
        };
        let forecast = self.forecast(&siklus.cycle_id, Some(kabupaten), None).await?;
        let realisasi = self.mape_realisasi(&siklus, kabupaten).await?;
        Ok(forecast
            .iter()
            .map(|f| {
                let (mape_realisasi, n) = realisasi.get(&f.komoditas_kode).copied().unzip();
                let wilayah = prediksi::proyeksi::label_wilayah(&f.kabupaten_nama);
                json!({
                    "id": format!("{}:{}:{}", siklus.cycle_id, f.komoditas_kode, f.kabupaten_kode),
                    "kode": null,
                    "komoditas_kode": f.komoditas_kode,
                    "komoditas_nama": f.komoditas_nama,
                    "nama": label_model(&f.model_nama),
                    "versi": f.versi(&siklus),
                    "mape": f.mape.map(round_2),
                    "drift": f.psi.map(|p| (p * 1000.0).round() / 1000.0),
                    "status": "PRODUKSI",
                    "dilatih_pada": siklus.cycle_timestamp,
                    "sumber": SUMBER_SIKLUS,
                    "catatan": format!(
                        "Terbit otomatis tiap jam dari siklus ML untuk {wilayah}.{}",
                        f.catatan_baseline().map(|c| format!(" {c}")).unwrap_or_default()
                    ),
                    "baseline_mape": f.mape_baseline.map(round_2),
                    "mape_realisasi": mape_realisasi,
                    "n_evaluasi": n.unwrap_or(0),
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn siklus() -> SiklusMl {
        serde_json::from_value(json!({
            "cycle_id": "C20261221T15Z", "cycle_timestamp": "2026-12-21T15:05:00.01+00:00", "data_cutoff": "2026-12-21",
            "duration_ms": 10, "status": "BERHASIL", "pesan": "", "versi_kode": "0.2.0", "target_inflasi": null,
            "jumlah": {}, "source_freshness": [], "model_metrics": {},
        }))
        .unwrap()
    }

    fn forecast(model: &str, mape: Option<f64>) -> ForecastTerbit {
        serde_json::from_value(json!({
            "komoditas_kode": "TLR", "komoditas_nama": "Telur ayam ras", "kabupaten_kode": "1171",
            "kabupaten_nama": "KOTA BANDA ACEH", "harga_terakhir": 30_000.0, "tanggal_terakhir": "2026-12-19",
            "satuan": "Rp/kg", "model_nama": model, "model_versi": "0.2.0", "is_fallback": model == "naive",
            "alasan": null, "n_kandidat": 2, "mape": mape, "rmse": null, "mape_baseline": mape, "psi": null,
            "riwayat": [],
            "kurva": [
                { "horizon": 7, "tanggal": "2026-12-28", "p10": 29_000.0, "p50": 30_000.0, "p90": 31_000.0 },
                { "horizon": 14, "tanggal": "2027-01-04", "p10": 28_500.0, "p50": 30_600.0, "p90": 32_000.0 },
                { "horizon": 30, "tanggal": "2027-01-20", "p10": null, "p50": null, "p90": null },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn projection_stops_at_the_requested_horizon_and_names_its_cycle() {
        let b = forecast("holt_winters", Some(4.0719)).bahan(&siklus(), 14, vec![]).unwrap();
        assert_eq!(b.jalur.len(), 2);
        assert_eq!((b.model_versi.as_str(), b.mape), ("0.2.0 · C20261221T15Z", Some(4.07)));
        assert_eq!(b.ringkasan().unwrap()["perubahan_pct"], 2.0);
        assert_eq!(b.catatan, None);
        // 30 days has no value and 10 days was never published.
        assert!(forecast("naive", None).bahan(&siklus(), 30, vec![]).is_none());
        assert!(forecast("naive", None).bahan(&siklus(), 10, vec![]).is_none());
    }

    #[test]
    fn a_carried_price_says_why() {
        assert!(forecast("naive", None).catatan_baseline().unwrap().contains("riwayat belum cukup"));
        assert!(forecast("naive", Some(3.0)).catatan_baseline().unwrap().contains("uji mundur"));
    }
}
