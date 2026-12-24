//! Read side of the ML cycles that the worker publishes hourly to PostgreSQL: cycles, forecasts with their last real
//! price, explanations, signals, clusters, macro indicators and the freshness of every crawled dataset.
//!
//! Only finished, live, non-synthetic cycles are visible here. Commodity codes are translated to the codes of the
//! master table (`prediksi::komoditas`), so one code means one product on every screen.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Datelike, Days, NaiveDate, Utc};
use kernel::KernelError;
use kernel::waktu::hari_wib;
use prediksi::kesegaran::{
    Asal, FALLBACK_BASELINE, HARGA_TERAKHIR, KonteksProyeksi, MODEL_GABUNGAN, Peringatan, RingkasModel, SERI_SUMBER_HARI, TitikCrawler,
    TitikLapangan, kartu_dari_json, model_terpilih_bawaan, model_terpilih_dari_json, peringatan_dari_json,
    seri_dari_baris, seri_dari_json,
};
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
    /// Columns written since migration 000147; empty for older cycles.
    #[serde(default)]
    pub cutoff_data: Option<NaiveDate>,
    #[serde(default)]
    pub model_terpilih: Value,
    #[serde(default)]
    pub seri_sumber: Value,
    #[serde(default)]
    pub kartu_kendala: Value,
    #[serde(default)]
    pub peringatan: Value,
}

/// How far one commodity's published price moved in one regency over the last `jendela_hari` days.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct PerubahanHarga {
    pub kabupaten_kode: String,
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub jendela_hari: i32,
    /// Day of the older price.
    pub sejak: NaiveDate,
    /// Day of the newest price.
    pub tanggal: NaiveDate,
    pub perubahan_pct: f64,
}

/// Windows of [`PerubahanHarga`], in days.
pub const JENDELA_PERUBAHAN: [i32; 3] = [7, 14, 30];

/// Model published when none beat the last price (`ModelFamily::Gabungan`).
const MODEL_CADANGAN: &str = "gabungan_model";

/// Official BPS inflation of one region in its newest published month.
#[derive(Debug, Clone, PartialEq)]
pub struct InflasiBps {
    pub periode: NaiveDate,
    pub mtm: f64,
    pub yoy: Option<f64>,
    pub ytd: Option<f64>,
}

/// Newest month per region from rows `(region, key, month, value)`. BPS publishes the month-on-month rate and the
/// index first; until the yearly rates follow they are computed from the index, as BPS does.
fn inflasi_terbaru(rows: &[(String, String, NaiveDate, f64)]) -> BTreeMap<String, InflasiBps> {
    let mut per: BTreeMap<(&str, &str), BTreeMap<NaiveDate, f64>> = BTreeMap::new();
    for (wilayah, kunci, periode, nilai) in rows {
        per.entry((wilayah.as_str(), kunci.as_str())).or_default().insert(*periode, *nilai);
    }
    let ambil = |w: &str, kunci: &str, t: NaiveDate| per.get(&(w, kunci)).and_then(|m| m.get(&t)).copied();
    let laju = |w: &str, t: NaiveDate, dasar: Option<NaiveDate>| {
        let (kini, lalu) = (ambil(w, "ihk", t)?, ambil(w, "ihk", dasar?)?);
        (lalu > 0.0).then(|| round_2((kini / lalu - 1.0) * 100.0))
    };
    per.iter()
        .filter(|((_, kunci), _)| *kunci == "inflasi_mtm")
        .filter_map(|((w, _), bulan)| {
            let (&periode, &mtm) = bulan.last_key_value()?;
            let (setahun, desember) = (
                NaiveDate::from_ymd_opt(periode.year() - 1, periode.month(), 1),
                NaiveDate::from_ymd_opt(periode.year() - 1, 12, 1),
            );
            let isi = InflasiBps {
                periode,
                mtm,
                yoy: ambil(w, "inflasi_yoy", periode).or_else(|| laju(w, periode, setahun)),
                ytd: ambil(w, "inflasi_ytd", periode).or_else(|| laju(w, periode, desember)),
            };
            Some(((*w).to_string(), isi))
        })
        .collect()
}

/// Name of the published model as shown to users.
pub fn label_model(nama: &str) -> &str {
    match nama {
        "naive" => "Baseline naif (harga terakhir dipertahankan)",
        "seasonal_naive" => "Baseline musiman",
        "holt" => "Holt",
        "holt_winters" => "Holt-Winters",
        "sarimax" => "SARIMAX",
        "hgb_quantile" => "GBDT kuantil (fitur eksogen)",
        "ridge_quantile" => "Ridge kuantil",
        "ridge_ets_ensemble" => "Ensembel ridge + Holt-Winters",
        "spatial_sar" => "Spasial SAR (atensi graf)",
        MODEL_CADANGAN => "Gabungan model (tren, hari besar, cuaca, tetangga)",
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

    /// Last real observation of the series: the cutoff the worker named, else its last price day.
    pub fn cutoff(&self) -> Option<NaiveDate> {
        self.cutoff_data.or(self.tanggal_terakhir)
    }

    /// Winning model as the worker described it, or what an older cycle knows about it.
    pub fn model_terpilih(&self, siklus: &SiklusMl) -> Value {
        model_terpilih_dari_json(&self.model_terpilih, Asal::SiklusMl).unwrap_or_else(|| {
            let kandidat = match (self.is_baseline(), self.mape_baseline) {
                (false, Some(mape)) => {
                    vec![("naive".to_string(), label_model("naive").to_string(), Some(mape))]
                }
                _ => Vec::new(),
            };
            let ringkas = RingkasModel {
                nama: label_model(&self.model_nama).into(),
                family: Some(self.model_nama.clone()),
                versi: self.versi(siklus),
                mape: self.mape,
                rmse: self.rmse,
                horizon_hari: self.kurva.iter().map(|t| t.horizon).max(),
                dilatih_pada: Some(siklus.cycle_timestamp.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
                cutoff_data: self.cutoff(),
                kandidat,
                metode_seleksi: self.mape.map(|_| "uji mundur siklus ML".to_string()),
            };
            model_terpilih_bawaan(&ringkas, Asal::SiklusMl)
        })
    }

    /// What a series without a proven model shows instead, and how far off it was.
    fn catatan_cadangan(&self) -> Peringatan {
        let persen = |m: f64| format!("{m:.1}%").replace('.', ",");
        if self.model_nama == MODEL_CADANGAN {
            let meleset = match (self.mape, self.mape_baseline) {
                (Some(m), Some(b)) => {
                    format!(" Pada uji data lalu rata-rata meleset {}, harga terakhir saja {}.", persen(m), persen(b))
                }
                (Some(m), None) => format!(" Pada uji data lalu rata-rata meleset {}.", persen(m)),
                _ => String::new(),
            };
            return Peringatan::baru(
                MODEL_GABUNGAN,
                format!(
                    "Garis mengikuti gabungan model tren harga, hari besar, cuaca, dan daerah tetangga.{meleset} Arahnya \
                     belum terbukti; pakai rentang bawah dan atas untuk keputusan."
                ),
            );
        }
        let meleset = self.mape.map_or(String::new(), |m| format!(" Rata-rata meleset {};", persen(m)));
        Peringatan::baru(
            HARGA_TERAKHIR,
            format!(
                "Prediksi memakai harga terakhir, karena pada uji data lalu belum ada model yang konsisten lebih \
                 tepat.{meleset} lihat rentang bawah dan atasnya untuk kemungkinan naik atau turun."
            )
            .replace("tepat. lihat", "tepat. Lihat"),
        )
    }

    /// Context of the series before `lengkapi`: cutoff, model, observed prices, cards and the worker's notes.
    pub fn konteks(&self, siklus: &SiklusMl) -> KonteksProyeksi {
        let (seri_crawler, seri_lapangan) = seri_dari_json(&self.seri_sumber);
        let mut peringatan = peringatan_dari_json(&self.peringatan);
        if self.is_fallback && !peringatan.iter().any(|p| p.kode == FALLBACK_BASELINE) {
            peringatan.push(self.catatan_cadangan());
        }
        KonteksProyeksi {
            cutoff_data: self.cutoff(),
            model_terpilih: Some(self.model_terpilih(siklus)),
            seri_crawler,
            seri_lapangan,
            kartu_kendala: kartu_dari_json(&self.kartu_kendala, hari_wib(Utc::now())),
            peringatan,
            ..KonteksProyeksi::default()
        }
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
            konteks: self.konteks(siklus),
        })
    }
}

/// The columns of migration 000147 of one published series.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct LampiranSeri {
    pub cutoff_data: Option<NaiveDate>,
    #[serde(default)]
    pub model_terpilih: Value,
    #[serde(default)]
    pub seri_sumber: Value,
    #[serde(default)]
    pub kartu_kendala: Value,
    #[serde(default)]
    pub peringatan: Value,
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
                        COALESCE(s.riwayat, '[]'::jsonb) AS riwayat, s.cutoff_data,
                        COALESCE(s.model_terpilih, '{}'::jsonb) AS model_terpilih,
                        -- Observed series are long; only a filtered read (one regency or one commodity) needs them.
                        CASE WHEN $2::text IS NULL AND $3::text IS NULL THEN '{}'::jsonb
                             ELSE COALESCE(s.seri_sumber, '{}'::jsonb) END AS seri_sumber,
                        COALESCE(s.kartu_kendala, '[]'::jsonb) AS kartu_kendala,
                        COALESCE(s.peringatan, '[]'::jsonb) AS peringatan,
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

    /// Newest official inflation per Aceh region (province and CPI cities) before the month of `cutoff`.
    pub async fn inflasi_bps(&self, cutoff: NaiveDate) -> Result<BTreeMap<String, InflasiBps>, KernelError> {
        let rows: Vec<(String, String, NaiveDate, f64)> = sqlx::query_as(
            "SELECT wilayah_kode::text, kunci::text, periode, nilai FROM indikator_makro
              WHERE sumber = 'BPS' AND dataset = 'bps_inflasi' AND wilayah_kode LIKE '11%'
                AND kunci IN ('ihk', 'inflasi_mtm', 'inflasi_yoy', 'inflasi_ytd')
                AND periode < date_trunc('month', $1::date) AND periode >= $1::date - 800",
        )
        .bind(cutoff)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("inflasi_bps", e))?;
        Ok(inflasi_terbaru(&rows))
    }

    /// Published price changes up to `cutoff` per regency and commodity. Both prices come from the same source, because
    /// SP2KP and PIHPS sit at different levels (see `urut_sumber`). A price older than a week before
    /// `cutoff`, or before the start of the window, does not count.
    pub async fn perubahan_harga(&self, cutoff: NaiveDate) -> Result<Vec<PerubahanHarga>, KernelError> {
        sqlx::query_as(concat!(
            "WITH h AS (
                 SELECT h.kabupaten_kode, h.komoditas_kode, h.sumber_id, h.tanggal, AVG(h.harga)::float8 AS harga
                   FROM harga_eksternal h
                   JOIN sumber_data s ON s.id = h.sumber_id AND s.kode IN ('SRC-BI', 'SRC-SP2KP')
                  WHERE h.tipe = 'KONSUMEN' AND h.harga > 0 AND h.tanggal BETWEEN $1::date - 44 AND $1::date
                  GROUP BY 1, 2, 3, 4),
             akhir AS (
                 SELECT DISTINCT ON (kabupaten_kode, komoditas_kode, sumber_id) *
                   FROM h WHERE tanggal >= $1::date - 7
                  ORDER BY kabupaten_kode, komoditas_kode, sumber_id, tanggal DESC)
             SELECT DISTINCT ON (a.kabupaten_kode, a.komoditas_kode, j.hari)
                    a.kabupaten_kode, a.komoditas_kode, k.nama AS komoditas_nama, j.hari AS jendela_hari,
                    l.tanggal AS sejak, a.tanggal, ROUND(((a.harga / l.harga - 1) * 100)::numeric, 1)::float8 AS perubahan_pct
               FROM akhir a
               JOIN komoditas k ON k.kode = a.komoditas_kode
               JOIN sumber_data s ON s.id = a.sumber_id
              CROSS JOIN UNNEST($2::int[]) AS j(hari)
              CROSS JOIN LATERAL (
                    SELECT h.tanggal, h.harga FROM h
                     WHERE h.kabupaten_kode = a.kabupaten_kode AND h.komoditas_kode = a.komoditas_kode
                       AND h.sumber_id = a.sumber_id
                       AND h.tanggal BETWEEN a.tanggal - j.hari - 7 AND a.tanggal - j.hari
                     ORDER BY h.tanggal DESC LIMIT 1) l
              ORDER BY a.kabupaten_kode, a.komoditas_kode, j.hari, ",
            urut_sumber!("s.kode", "a.tanggal", "$1::date"),
        ))
        .bind(cutoff)
        .bind(&JENDELA_PERUBAHAN[..])
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("perubahan_harga", e))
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
                    detail: "Pengaruh terhadap harga pada horizon 14 hari".into(),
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

    /// Projection of one commodity in a published cycle, with its factors.
    pub async fn proyeksi_siklus(
        &self,
        siklus: &SiklusMl,
        komoditas: &str,
        kabupaten: &str,
        horizon: i32,
    ) -> Result<Option<BahanProyeksi>, KernelError> {
        let Some(f) = self.forecast(&siklus.cycle_id, Some(kabupaten), Some(komoditas)).await?.pop() else {
            return Ok(None);
        };
        let faktor = self.faktor_forecast(&siklus.cycle_id, kabupaten, komoditas).await?;
        Ok(f.bahan(siklus, horizon, faktor))
    }

    /// Regencies with a projection at `horizon` in a cycle, per user-facing commodity code.
    pub async fn wilayah_forecast(
        &self,
        cycle_id: &str,
        komoditas: Option<&str>,
        horizon: i32,
    ) -> Result<BTreeMap<String, BTreeSet<String>>, KernelError> {
        let kode = match komoditas.map(kode_siklus) {
            Some(None) => return Ok(BTreeMap::new()),
            Some(kode) => kode,
            None => None,
        };
        let rows: Vec<(String, Vec<String>)> = sqlx::query_as(
            "SELECT komoditas_kode::text, array_agg(DISTINCT kode_bps::text)
               FROM ml_predictions
              WHERE cycle_id = $1 AND task_type = 'FORECAST' AND horizon_hari = $2
                AND ($3::text IS NULL OR komoditas_kode = $3)
              GROUP BY komoditas_kode",
        )
        .bind(cycle_id)
        .bind(horizon)
        .bind(kode)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("wilayah_forecast", e))?;
        let mut per: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (kode, wilayah) in rows {
            per.entry(kode_tampilan(&kode).to_string()).or_default().extend(wilayah);
        }
        Ok(per)
    }

    /// Columns of migration 000147 of one series of a cycle; `None` when the cycle has no such series.
    pub async fn lampiran_seri(
        &self,
        cycle_id: &str,
        kabupaten: &str,
        komoditas: &str,
    ) -> Result<Option<LampiranSeri>, KernelError> {
        let Some(kode) = kode_siklus(komoditas) else {
            return Ok(None);
        };
        sqlx::query_scalar::<_, Value>(
            "SELECT to_jsonb(t) FROM (
                 SELECT cutoff_data, model_terpilih, seri_sumber, kartu_kendala, peringatan
                   FROM ml_forecast_series WHERE cycle_id = $1 AND kode_bps = $2 AND komoditas_kode = $3) t",
        )
        .bind(cycle_id)
        .bind(kabupaten)
        .bind(kode)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_db("lampiran_seri", e))?
        .map(|v| baca("lampiran_seri", v))
        .transpose()
    }

    /// Observed consumer prices of the last 90 days up to `hari_ini`: crawled official prices per source, and the
    /// daily average of validated field entries with their count. Used when a series carries none of its own.
    pub async fn seri_observasi(
        &self,
        komoditas: &str,
        kabupaten: &str,
        hari_ini: NaiveDate,
    ) -> Result<(Vec<TitikCrawler>, Vec<TitikLapangan>), KernelError> {
        let sejak = hari_ini.checked_sub_days(Days::new(SERI_SUMBER_HARI)).unwrap_or(hari_ini);
        let crawler: Vec<(NaiveDate, f64, String)> = sqlx::query_as(
            "SELECT h.tanggal, AVG(h.harga)::float8, s.kode::text
               FROM harga_eksternal h JOIN sumber_data s ON s.id = h.sumber_id
              WHERE h.komoditas_kode = $1 AND h.kabupaten_kode = $2 AND h.tipe = 'KONSUMEN'
                AND h.tanggal BETWEEN $3 AND $4 AND h.harga > 0
              GROUP BY h.tanggal, s.kode
              ORDER BY h.tanggal, s.kode",
        )
        .bind(komoditas)
        .bind(kabupaten)
        .bind(sejak)
        .bind(hari_ini)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("seri_observasi_crawler", e))?;
        let lapangan: Vec<(NaiveDate, f64, i64)> = sqlx::query_as(
            "SELECT (e.dicatat_pada AT TIME ZONE 'Asia/Jakarta')::date AS tanggal, AVG(e.harga)::float8, COUNT(*)
               FROM entri_harga e JOIN pasar ps ON ps.kode = e.pasar_id
              WHERE e.komoditas_kode = $1 AND ps.kabupaten_kode = $2 AND e.tipe = 'KONSUMEN'
                AND e.status IN ('DIVALIDASI', 'DIPUBLIKASI') AND e.harga > 0
                AND e.dicatat_pada >= ($3::date::timestamp AT TIME ZONE 'Asia/Jakarta')
                AND e.dicatat_pada < (($4::date + 1)::timestamp AT TIME ZONE 'Asia/Jakarta')
              GROUP BY 1
              ORDER BY 1",
        )
        .bind(komoditas)
        .bind(kabupaten)
        .bind(sejak)
        .bind(hari_ini)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| map_db("seri_observasi_lapangan", e))?;
        Ok(seri_dari_baris(crawler, lapangan))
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
                    "asal_model": SUMBER_SIKLUS,
                    "label_sumber": format!("Siklus ML · {} (terbit otomatis)", siklus.cycle_id),
                    "cycle_id": siklus.cycle_id,
                    "cutoff_data": f.cutoff(),
                    "catatan": format!(
                        "Terbit otomatis dari siklus ML saat ada harga baru untuk {wilayah}.{}",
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
    fn a_new_series_brings_its_cutoff_model_series_and_cards_and_an_old_one_still_reads() {
        let lama = forecast("holt_winters", Some(4.0));
        let k = lama.konteks(&siklus());
        // Older cycles: the last price day is the cutoff and the model is described from the row itself.
        assert_eq!(k.cutoff_data, NaiveDate::from_ymd_opt(2026, 12, 19));
        let m = k.model_terpilih.unwrap();
        assert_eq!(
            (&m["family"], &m["sumber"], &m["mape_pct"]),
            (&json!("holt_winters"), &json!("SIKLUS_ML"), &json!(4.0))
        );
        assert_eq!(m["kandidat"][1]["family"], "naive");
        assert!(k.seri_crawler.is_empty() && k.kartu_kendala.is_empty() && k.peringatan.is_empty());
        // Holding the last price is a choice, not a failure; a model that failed keeps its own warning.
        let pesan = |m: Option<f64>| forecast("naive", m).konteks(&siklus()).peringatan;
        assert_eq!((pesan(None).len(), pesan(None)[0].kode.as_str()), (1, HARGA_TERAKHIR));
        assert!(pesan(None)[0].pesan.contains("tepat. Lihat rentang"));
        assert!(pesan(Some(5.36))[0].pesan.contains("Rata-rata meleset 5,4%; lihat rentang"));
        let mut gagal = forecast("naive", Some(5.0));
        gagal.peringatan = json!([{ "kode": FALLBACK_BASELINE, "pesan": "SARIMAX ditolak" }]);
        let gagal = gagal.konteks(&siklus()).peringatan;
        assert_eq!((gagal.len(), gagal[0].kode.as_str()), (1, FALLBACK_BASELINE));

        let mut baru = forecast("holt_winters", Some(4.0));
        baru.cutoff_data = NaiveDate::from_ymd_opt(2026, 12, 21);
        baru.model_terpilih = json!({ "nama": "Ensemble", "family": "ensemble", "mape_pct": 2.5,
                                       "proporsi_sumber": { "crawler": 0.8, "lapangan": 0.2 } });
        baru.seri_sumber = json!({ "crawler": [{ "tanggal": "2026-12-21", "nilai": 30500, "sumber": "PIHPS" }],
                                   "lapangan": [{ "tanggal": "2026-12-20", "nilai": 30200, "n": 3 }] });
        baru.kartu_kendala = json!([{ "kelompok": "NERACA", "judul": "Defisit pasokan", "arah": "NAIK",
                                      "kontribusi_pct": 1.2, "skor": 0.6, "sumber_bukti": ["Surplus-Defisit"] }]);
        baru.peringatan = json!([{ "kode": "SERI_PENDEK", "pesan": "Seri lapangan pendek" }]);
        let k = baru.konteks(&siklus());
        assert_eq!(k.cutoff_data, NaiveDate::from_ymd_opt(2026, 12, 21));
        assert_eq!(k.model_terpilih.as_ref().unwrap()["proporsi_sumber"]["lapangan"], 0.2);
        assert_eq!((k.seri_crawler.len(), k.seri_lapangan[0].n), (1, 3));
        assert_eq!(
            (k.kartu_kendala[0].kelompok.as_str(), k.peringatan[0].kode.as_str()),
            ("NERACA", "SERI_PENDEK")
        );
        let b = baru.bahan(&siklus(), 14, vec![]).unwrap();
        assert_eq!(b.cutoff(), NaiveDate::from_ymd_opt(2026, 12, 21));
    }

    #[test]
    fn a_blended_line_says_how_far_off_it_was() {
        let mut f = forecast("gabungan_model", Some(9.92));
        (f.is_fallback, f.mape_baseline) = (true, Some(9.8));
        let p = f.konteks(&siklus()).peringatan;
        assert_eq!((p.len(), p[0].kode.as_str()), (1, MODEL_GABUNGAN));
        assert!(p[0].pesan.contains("meleset 9,9%, harga terakhir saja 9,8%"), "{}", p[0].pesan);
        assert!(!f.is_baseline() && f.catatan_baseline().is_none());
    }

    #[test]
    fn yearly_inflation_bps_has_not_published_comes_from_the_index() {
        let t = |y, m| NaiveDate::from_ymd_opt(y, m, 1).unwrap();
        let r = |k: &str, p: NaiveDate, v: f64| ("11".to_string(), k.to_string(), p, v);
        let rows = [
            r("ihk", t(2025, 11), 100.0),
            r("ihk", t(2025, 12), 104.0),
            r("ihk", t(2026, 11), 105.5),
            r("inflasi_mtm", t(2026, 10), 0.13),
            r("inflasi_mtm", t(2026, 11), -0.2),
            r("inflasi_yoy", t(2026, 10), 5.05),
        ];
        let isi = &inflasi_terbaru(&rows)["11"];
        assert_eq!((isi.periode, isi.mtm, isi.yoy, isi.ytd), (t(2026, 11), -0.2, Some(5.5), Some(1.44)));
        assert!(inflasi_terbaru(&rows[..3]).is_empty());
    }

    #[test]
    fn a_carried_price_says_why() {
        assert!(forecast("naive", None).catatan_baseline().unwrap().contains("riwayat belum cukup"));
        assert!(forecast("naive", Some(3.0)).catatan_baseline().unwrap().contains("uji mundur"));
    }
}
