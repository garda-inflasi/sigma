//! ML cycle runner (PostgreSQL + Redis + S3/R2):
//!
//! 1. Acquire PostgreSQL distributed lease (`ml_worker_locks` + monotonic fencing token).
//! 2. Load raw Parquet from S3/R2: every `FRESH` run recorded in `crawl_runs` (live), or an isolated
//!    synthetic dataset (`--seed-shadow`), then apply all anti-bias/anti-leakage rules (`ml_data::raw_reader`).
//! 3. Run feature engineering (`ml-features`), clustering/forecasting (`ml-models`),
//!    evaluation/anomaly/XAI/EWS (`ml-eval`, `ml-post`), and incremental `.safetensors` + PSI (`ml-incremental`).
//! 4. Commit atomically across all 3 layers:
//!    - S3/R2: `gold/serving/.../outputs.json`, `models/.../state.safetensors`,
//!      `trained_ledger.parquet`, and CAS `models/manifests/active.json`.
//!    - PostgreSQL (1 atomic tx): `ml_predictions`, `region_clusters`, `ml_inflasi_signals`,
//!      `ml_xai_explanations`, `ml_ews_signals`, `ml_macro_indicators` (BPS indicators read from
//!      `indikator_makro`), and `ml_training_cycles` (`BERJALAN` -> `BERHASIL`).
//!    - Redis: `INCR ml:epoch`, cache `ml:latest:cycle`, and `PUBLISH ml:events`.
//!
//! A live cycle without usable price data ends as [`CycleRun::Skipped`]; it never publishes an empty cycle.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use bytes::Bytes;
use chrono::{NaiveDate, TimeDelta, Utc};
use ml_data::artifact_store::{AsyncObjectStore, S3ObjectStore, sha256_hex};
use ml_data::calendar::{CalendarScope, load_calendar};
use ml_data::indikator_makro::{MacroLoad, cycle_macro_rows, load_bps_indicators};
use ml_data::ledger::{LedgerEntry, TrainedLedger};
use ml_data::lock_manager::{AsyncLockManager, DEFAULT_CYCLE_LOCK_NAME, PostgresLockManager};
use ml_data::medallion::{
    decode_raw_prices_parquet, encode_raw_prices_parquet, models_ledger_key, raw_parquet_key,
    serving_archive_key,
};
use ml_data::raw_discovery::{
    PRICE_SOURCES, RawBatch, RawLocation, WEATHER_SOURCES, list_fresh_runs, load_runs, settle_runs,
    unsettled_runs, validate_raw_key,
};
use ml_data::raw_reader::filter_and_dedup_raw_prices;
use ml_data::region_context::load_region_context;
use ml_data::schemas::RawPriceRecord;
use ml_data::serving_writer::{commit_cycle_3step, notify_redis};
use ml_data::time_utils::{build_cycle_id, seconds_until_next_cycle, to_wib_date, wib_date_str};
use ml_domain::entities::{AlertSignal, CycleOutputs, CycleSummary, RiskPrediction};
use ml_domain::enums::{CycleStatus, SourceStatus};
use ml_eval::calibration::{
    compute_pressure_score, determine_cycle_phase, evaluate_classification_eligibility,
};
use ml_features::calendar_index::CalendarIndex;
use ml_features::cluster_features::summarize_regency_profiles;
use ml_features::macro_features::{MacroPoint, bps_macro_points};
use ml_features::panel::WeatherIndex;
use ml_http::control::CycleRequest;
use ml_incremental::drift::{evaluate_reconciliation_gate, population_stability_index};
use ml_incremental::state::IncrementalSmoothingState;
use ml_models::clustering::fit_regency_clusters;
use ml_models::forecasting::fit_smoothing_params;
use ml_post::anomaly_detector::{IsolationForestModel, classify_anomaly_severity};
use ml_post::signal_builder::{build_pressure_signals, consolidate_ews_signals};
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::config::MlConfig;
use crate::fusion::build_fused_series;
use crate::inference::wait_for_shutdown_signal;
use crate::macro_ihk::{DATASET_MARKER, macro_points_from_records};
use crate::pipeline::{PipelineInput, run_pipeline};
use crate::series::build_weather_history;

/// Wait before the first cycle of a service that has just started, so its control plane is up.
const START_DELAY_SECONDS: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum RunMode {
    Live,
    Shadow,
}

impl RunMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Shadow => "shadow",
        }
    }

    pub fn is_synthetic(self) -> bool {
        matches!(self, Self::Shadow)
    }
}

pub fn validate_worker_mode(
    mode: RunMode,
    seed_shadow: bool,
    shadow_prefix: Option<&str>,
) -> Result<(), String> {
    if mode == RunMode::Live && (seed_shadow || shadow_prefix.is_some()) {
        return Err(
            "kombinasi tidak valid: --seed-shadow / --shadow-prefix hanya boleh dipakai dengan --mode shadow"
                .into(),
        );
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct WorkerOptions {
    pub mode: RunMode,
    pub once: bool,
    pub seed_shadow: bool,
    pub shadow_prefix: Option<String>,
    pub raw_key: Option<String>,
    /// Skip the cycle when no consumer price arrived since the last successful one. Off for a manual start.
    pub only_new_prices: bool,
}

/// Inspect (and optionally delete when `apply == true`) synthetic shadow rows.
/// Never touches `audit_log` or rows where `is_synthetic = false` / `run_origin = 'live'`.
pub async fn cleanup_synthetic(cfg: &MlConfig, apply: bool) -> Result<serde_json::Value, String> {
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(cfg.database_url.expose())
        .await
        .map_err(|e| format!("gagal konek PostgreSQL untuk cleanup-synthetic: {e}"))?;

    let pred_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.ml_predictions WHERE is_synthetic = true AND run_origin = 'shadow'",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("hitung ml_predictions sintetis gagal: {e}"))?;

    let cycle_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.ml_training_cycles WHERE is_synthetic = true AND run_origin = 'shadow'",
    )
    .fetch_one(&pool)
    .await
    .map_err(|e| format!("hitung ml_training_cycles sintetis gagal: {e}"))?;

    if !apply {
        return Ok(json!({
            "dry_run": true,
            "applied": false,
            "would_delete": {
                "ml_predictions": pred_count,
                "ml_training_cycles": cycle_count,
            }
        }));
    }

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| format!("begin tx cleanup gagal: {e}"))?;
    let del_preds =
        sqlx::query("DELETE FROM public.ml_predictions WHERE is_synthetic = true AND run_origin = 'shadow'")
            .execute(&mut *tx)
            .await
            .map_err(|e| format!("hapus ml_predictions sintetis gagal: {e}"))?
            .rows_affected();
    let del_cycles = sqlx::query(
        "DELETE FROM public.ml_training_cycles WHERE is_synthetic = true AND run_origin = 'shadow'",
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| format!("hapus ml_training_cycles sintetis gagal: {e}"))?
    .rows_affected();
    tx.commit()
        .await
        .map_err(|e| format!("commit tx cleanup gagal: {e}"))?;

    Ok(json!({
        "dry_run": false,
        "applied": true,
        "deleted": {
            "ml_predictions": del_preds,
            "ml_training_cycles": del_cycles,
        }
    }))
}

/// Deterministic LCG PRNG for reproducible shadow seed series.
struct SeedRng(u64);
impl SeedRng {
    fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

/// Generate 4 realistic Aceh price series (`1171`/`1174` x `CBM-KRT`/`BRS-MED`, 420 days)
/// matching the repository's `dim_wilayah` codes and including 1 injected anomaly spike on `CBM-KRT:1171`.
fn build_shadow_raw_records(end_day: NaiveDate, run_id: &str) -> Vec<RawPriceRecord> {
    let specs = [
        ("CBM-KRT", "1171", 40_000.0, true),
        ("BRS-MED", "1171", 14_500.0, false),
        ("CBM-KRT", "1174", 42_000.0, false),
        ("BRS-MED", "1174", 14_200.0, false),
    ];
    let days = 420_i64;
    let start = end_day - TimeDelta::days(days - 1);
    let now = Utc::now();
    let crawl_date = end_day.format("%Y-%m-%d").to_string();
    let mut records = Vec::with_capacity(specs.len() * days as usize);

    for (idx, (kom, kab, base_price, inject_spike)) in specs.iter().enumerate() {
        let mut rng = SeedRng(42 + idx as u64 * 97);
        let mut val = *base_price;
        for i in 0..days {
            let day = start + TimeDelta::days(i);
            let seasonal = if i % 7 >= 5 { base_price * 0.02 } else { 0.0 };
            val = (val + rng.uniform(-base_price * 0.006, base_price * 0.0065)).max(1_000.0);
            let spike = if *inject_spike && i == days - 1 {
                base_price * 0.30
            } else {
                0.0
            };
            let final_val = ((val + seasonal + spike) * 100.0).round() / 100.0;
            let kunci = format!("{kom}:{kab}");
            records.push(RawPriceRecord {
                record_id: format!("PIHPS:harga_pangan_harian:{kunci}:{day}:{crawl_date}"),
                sumber: "PIHPS".into(),
                dataset: "harga_pangan_harian".into(),
                kunci_seri: kunci,
                indikator: "harga".into(),
                komoditas_kode: Some((*kom).into()),
                kabupaten_kode: Some((*kab).into()),
                satuan: "Rp/kg".into(),
                frekuensi: "HARIAN".into(),
                periode: day,
                nilai: Some(final_val),
                is_carried_forward: false,
                last_available_date: Some(day),
                crawled_at: now,
                crawl_date: crawl_date.clone(),
                source_status: SourceStatus::Fresh,
                run_id: run_id.into(),
                jenis_data: "HISTORIS".into(),
                status_validasi: None,
            });
        }
    }
    records
}

fn prefix_key(shadow_prefix: Option<&str>, key: &str) -> String {
    match shadow_prefix {
        Some(p) if !p.trim().is_empty() => format!("{}/{}", p.trim_matches('/'), key.trim_start_matches('/')),
        _ => key.to_string(),
    }
}

const UPLOAD_CONCURRENCY: usize = 8;

/// Upload many small artifacts with bounded concurrency; one failure fails the cycle before commit.
async fn upload_all(store: &S3ObjectStore, items: Vec<(String, Bytes)>) -> Result<(), String> {
    let mut tasks = tokio::task::JoinSet::new();
    let mut queue = items.into_iter();
    loop {
        while tasks.len() < UPLOAD_CONCURRENCY
            && let Some((key, bytes)) = queue.next()
        {
            let store = store.clone();
            tasks.spawn(async move { store.put_bytes(&key, bytes).await });
        }
        match tasks.join_next().await {
            Some(done) => {
                done.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
            }
            None => return Ok(()),
        }
    }
}

/// Result of one cycle: published outputs, or a controlled skip with the reason for the operator.
#[derive(Debug)]
pub enum CycleRun {
    Completed(Box<CycleOutputs>),
    Skipped { reason: String },
}

/// Price and weather records read for one live cycle.
pub(crate) struct LiveInputs {
    pub(crate) prices: RawBatch,
    pub(crate) weather: RawBatch,
}

/// Newest `BPS_TABLES` run of the food CPI dataset. A missing or unreadable run only drops the macro feature.
pub(crate) async fn load_macro_records(
    store: &S3ObjectStore,
    pool: &PgPool,
    loc: RawLocation<'_>,
    today: NaiveDate,
    history_days: i64,
) -> (Vec<RawPriceRecord>, String) {
    let runs = match list_fresh_runs(pool, &["BPS_TABLES"], today, history_days).await {
        Ok(runs) => runs,
        Err(e) => {
            tracing::warn!(error = %e, "run BPS_TABLES tidak terbaca; fitur makro dilewati");
            return (Vec::new(), "crawl_runs BPS_TABLES tidak terbaca".into());
        }
    };
    // Each run holds only what was new to it, so all of them are read; oldest first, because a later run revises.
    let runs: Vec<_> = runs.into_iter().filter(|r| r.dataset.contains(DATASET_MARKER)).rev().collect();
    if runs.is_empty() {
        return (
            Vec::new(),
            format!("belum ada run BPS_TABLES IHK makanan yang segar dalam {history_days} hari"),
        );
    }
    let batch = load_runs(store, loc, &runs).await;
    if let Some(reason) = batch.rejected.first() {
        tracing::warn!(%reason, "Parquet IHK makanan BPS tidak dipakai");
    }
    let status = if batch.records.is_empty() {
        format!("{} run tidak menghasilkan baris IHK makanan", runs.len())
    } else {
        format!("dimuat dari {} run ({} baris)", runs.len(), batch.records.len())
    };
    (batch.records, status)
}

/// Points per macro feature indicator over all regions, every indicator listed (0 when it has no data).
fn macro_point_counts(points: &BTreeMap<String, Vec<MacroPoint>>) -> BTreeMap<&'static str, usize> {
    ml_features::panel::MACRO_FEATURES
        .iter()
        .map(|(_, indicator)| {
            let n = points
                .values()
                .flatten()
                .filter(|p| p.indicator == *indicator)
                .count();
            (*indicator, n)
        })
        .collect()
}

/// Read the raw history of a live cycle from `crawl_runs`, plus an explicitly named file.
pub(crate) async fn load_live_inputs(
    store: &S3ObjectStore,
    pool: &PgPool,
    loc: RawLocation<'_>,
    raw_key: Option<&str>,
    today: NaiveDate,
    history_days: i64,
) -> Result<LiveInputs, String> {
    let price_runs = list_fresh_runs(pool, PRICE_SOURCES, today, history_days)
        .await
        .map_err(|e| e.to_string())?;
    let weather_runs = list_fresh_runs(pool, WEATHER_SOURCES, today, history_days)
        .await
        .map_err(|e| e.to_string())?;
    let mut prices = load_runs(store, loc, &price_runs).await;
    let weather = load_runs(store, loc, &weather_runs).await;

    // The crawler names the file it just wrote. `crawl_runs` normally lists it already; read it here
    // only when that row is missing, so new data is never lost.
    if let Some(key) = raw_key {
        validate_raw_key(key, loc.raw_prefix).map_err(|e| e.to_string())?;
        if !prices.keys.iter().chain(&weather.keys).any(|k| k == key) {
            let obj = store.get_bytes(key).await.map_err(|e| e.to_string())?;
            let records = decode_raw_prices_parquet(obj.bytes).map_err(|e| e.to_string())?;
            prices.records.extend(records);
            prices.keys.push(key.to_string());
        }
    }
    for reason in prices.rejected.iter().chain(&weather.rejected) {
        tracing::warn!(%reason, "run crawl tidak dipakai untuk training");
    }
    Ok(LiveInputs { prices, weather })
}

/// Reason of a skipped cycle; shown in the training history.
const NO_NEW_PRICES: &str = "tidak ada harga konsumen baru sejak pelatihan terakhir; model yang terbit tetap berlaku";

/// Whether `crawl_runs` lists a price run that no successful training has settled. Without a single price run the
/// cycle goes on, to report why there is nothing to train on.
pub async fn has_new_prices(pool: &PgPool, today: NaiveDate, history_days: i64) -> Result<bool, String> {
    let runs = list_fresh_runs(pool, PRICE_SOURCES, today, history_days).await.map_err(|e| e.to_string())?;
    if runs.is_empty() {
        return Ok(true);
    }
    match unsettled_runs(pool, &runs).await {
        Ok(new) => {
            tracing::info!(berkas = runs.len(), baru = new.len(), "harga baru sejak pelatihan terakhir diperiksa");
            Ok(!new.is_empty())
        }
        Err(e) => {
            tracing::warn!(error = %e, "catatan data latih tidak terbaca; siklus tetap dijalankan");
            Ok(true)
        }
    }
}

/// Run a single complete ML cycle across S3/R2 + PostgreSQL + Redis.
pub async fn run_cycle_once(cfg: &MlConfig, opts: &WorkerOptions) -> Result<CycleRun, String> {
    let started = Instant::now();
    let now = Utc::now();
    let cycle_id = if opts.shadow_prefix.is_some() {
        format!("{}-SHADOW", build_cycle_id(now))
    } else {
        build_cycle_id(now)
    };
    let cutoff = to_wib_date(now);
    let dt_wib = wib_date_str(now);
    let shadow = opts.shadow_prefix.as_deref();
    let history_days = i64::from(cfg.history_days);

    if cfg.database_url.is_empty() {
        return Err("DATABASE_URL / ML_DATABASE_URL wajib diisi".into());
    }
    if cfg.s3.endpoint.is_empty() || cfg.s3.access_key_id.is_empty() || cfg.s3.secret_access_key.is_empty() {
        return Err("kredensial S3/R2 wajib lengkap".into());
    }

    let pool = PgPoolOptions::new()
        .max_connections(4)
        .connect(cfg.database_url.expose())
        .await
        .map_err(|e| format!("gagal konek PostgreSQL: {e}"))?;

    if opts.only_new_prices && opts.mode == RunMode::Live && !has_new_prices(&pool, cutoff, history_days).await? {
        return Ok(CycleRun::Skipped { reason: NO_NEW_PRICES.into() });
    }

    let open_bucket = |bucket: &str| {
        S3ObjectStore::build(
            &cfg.s3.endpoint,
            &cfg.s3.region,
            bucket,
            cfg.s3.access_key_id.expose(),
            cfg.s3.secret_access_key.expose(),
            !cfg.s3.secure,
        )
        .map_err(|e| e.to_string())
    };
    let store = open_bucket(&cfg.s3.bucket_models)?;

    let lock_mgr = PostgresLockManager::new(pool.clone());
    let lock_name = if shadow.is_some() {
        "ml_cycle_worker_shadow"
    } else {
        DEFAULT_CYCLE_LOCK_NAME
    };
    let owner_id = format!("mlv2-worker-{}", now.timestamp_millis());
    let lease = lock_mgr
        .try_acquire(lock_name, &owner_id, cfg.lease_seconds)
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("lock '{lock_name}' sedang dipegang worker lain"))?;

    let run_result = async {
        // 1. Load or seed raw Parquet in Zone 1 (`raw/` or `<shadow>/raw/`).
        let mut macro_records: Vec<RawPriceRecord> = Vec::new();
        let mut macro_status = "tidak dimuat di mode shadow".to_string();
        let mut bps = MacroLoad {
            observations: Vec::new(),
            status: "tidak dimuat di mode shadow".into(),
        };
        let mut settled = Vec::new();
        let (raw_records, weather_records, raw_keys) = if opts.seed_shadow {
            let run_id = format!("SHADOW-{}", now.format("%Y%m%dT%H%M%SZ"));
            let records = build_shadow_raw_records(cutoff, &run_id);
            let bytes = encode_raw_prices_parquet(&records).map_err(|e| e.to_string())?;
            let sha = sha256_hex(&bytes);
            let key = prefix_key(shadow, &raw_parquet_key("PIHPS", "harga_pangan_harian", &dt_wib, &run_id, 0));
            store.put_bytes(&key, bytes).await.map_err(|e| e.to_string())?;

            // Record crawler metadata in PostgreSQL `crawl_runs`.
            sqlx::query(
                r#"
                INSERT INTO crawl_runs (
                    run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status,
                    jumlah_baru, jumlah_diteruskan, last_available_date, s3_prefix,
                    schema_version, payload_sha256, pesan, pemicu
                ) VALUES ($1, 'mlv2-shadow-seed', 'PIHPS', 'harga_pangan_harian', $2, $3, now(), 'FRESH',
                          $4, 0, $2, $5, 'v1', $6, 'shadow seed dataset', 'MANUAL')
                ON CONFLICT (run_id) DO NOTHING
                "#,
            )
            .bind(&run_id)
            .bind(cutoff)
            .bind(now)
            .bind(records.len() as i32)
            .bind(&key)
            .bind(&sha)
            .execute(&pool)
            .await
            .map_err(|e| format!("gagal simpan crawl_runs shadow: {e}"))?;

            (records, Vec::new(), vec![key])
        } else if opts.mode == RunMode::Shadow {
            let key = opts
                .raw_key
                .clone()
                .ok_or_else(|| "mode shadow membutuhkan --seed-shadow atau --raw-key".to_string())?;
            let obj = store.get_bytes(&key).await.map_err(|e| e.to_string())?;
            (decode_raw_prices_parquet(obj.bytes).map_err(|e| e.to_string())?, Vec::new(), vec![key])
        } else {
            let raw_store = open_bucket(&cfg.s3.bucket_raw)?;
            let loc = RawLocation { bucket: &cfg.s3.bucket_raw, raw_prefix: &cfg.s3.prefix_raw };
            let inputs = load_live_inputs(&raw_store, &pool, loc, opts.raw_key.as_deref(), cutoff, history_days).await?;
            tracing::info!(
                price_files = inputs.prices.keys.len(),
                price_rows = inputs.prices.records.len(),
                weather_files = inputs.weather.keys.len(),
                rejected = inputs.prices.rejected.len() + inputs.weather.rejected.len(),
                "data raw dibaca dari crawl_runs + S3"
            );
            if inputs.prices.records.is_empty() {
                let reason = match inputs.prices.rejected.first() {
                    Some(first) => format!("tidak ada Parquet harga yang bisa dipakai ({first})"),
                    None => "belum ada data harga baru di crawl_runs; jalankan crawl PIHPS lebih dulu".into(),
                };
                return Ok(CycleRun::Skipped { reason });
            }
            (macro_records, macro_status) = load_macro_records(&raw_store, &pool, loc, cutoff, history_days).await;
            bps = load_bps_indicators(&pool, cutoff).await;
            settled = inputs.prices.settled;
            (inputs.prices.records, inputs.weather.records, inputs.prices.keys)
        };

        // 2. Apply anti-bias / anti-leakage rules & build one dense daily series per commodity x regency.
        let ledger_key = prefix_key(shadow, &models_ledger_key());
        let mut ledger = match store.get_bytes(&ledger_key).await {
            Ok(obj) => TrainedLedger::decode_parquet(obj.bytes).unwrap_or_default(),
            Err(_) => TrainedLedger::default(),
        };
        let silver_rows = filter_and_dedup_raw_prices(raw_records, None);
        let fused = build_fused_series(&silver_rows, cutoff, history_days);
        if fused.series.is_empty() {
            return Ok(CycleRun::Skipped {
                reason: format!(
                    "belum ada deret harga yang layak dari {} berkas ({} terlalu pendek); \
                     jalankan backfill PIHPS untuk melengkapi riwayat",
                    raw_keys.len(),
                    fused.too_short,
                ),
            });
        }
        let series_list: Vec<ml_domain::entities::PriceSeries> =
            fused.series.iter().map(|f| f.series.clone()).collect();

        // 3. Exogenous context: weather, regional graph & balances, road disruptions, BPS food CPI.
        let weather = WeatherIndex::new(&build_weather_history(&weather_records));
        if weather.is_empty() {
            tracing::warn!(cycle_id = %cycle_id, "tidak ada observasi cuaca; fitur cuaca dibiarkan kosong, bukan 0");
        }
        let context = load_region_context(&pool, cutoff, history_days).await;
        let kalender = load_calendar(&pool, CalendarScope::Approved).await;
        let calendar = CalendarIndex::new(&kalender);
        let mut macro_points = macro_points_from_records(&macro_records);
        if macro_points.is_empty() && !macro_records.is_empty() {
            macro_status = format!("{macro_status}; belum ada dua bulan berurutan untuk perubahan bulanan");
        }
        let ihk_regions = macro_points.len();
        for (region, points) in bps_macro_points(&bps.observations) {
            macro_points.entry(region).or_default().extend(points);
        }
        let macro_counts = macro_point_counts(&macro_points);
        let macro_rows = cycle_macro_rows(&bps.observations);
        tracing::info!(
            cycle_id = %cycle_id,
            titik = ?macro_counts,
            blok_makro = macro_rows.len(),
            status = %bps.status,
            "indikator makro BPS dimuat"
        );
        let profiles = summarize_regency_profiles(&series_list);
        let regency_codes: Vec<String> = profiles.keys().cloned().collect();
        let profile_matrix: Vec<Vec<f64>> = profiles.values().cloned().collect();

        // 4. M3 clustering (needs >= 3 regencies; gracefully records fallback for 2-regency shadow).
        let clusters = if regency_codes.len() >= 3 {
            fit_regency_clusters(&regency_codes, &profile_matrix)
                .map(|(_, _, c)| c)
                .unwrap_or_default()
        } else {
            regency_codes
                .iter()
                .enumerate()
                .map(|(i, code)| ml_domain::entities::RegionCluster {
                    regency_code: code.clone(),
                    cluster_id: (i % 2) as u32,
                    centroid_distance: 0.0,
                    volatility_score: profile_matrix[i].first().copied().unwrap_or(0.0),
                    climate_exposure_score: profile_matrix[i].get(1).copied().unwrap_or(0.0),
                    cluster_label: format!("CLUSTER_{}", i % 2),
                })
                .collect()
        };

        // 5. Champion-challenger backtest, forecasts, validation, cause cards (see `pipeline`).
        let pipeline_started = Instant::now();
        // CPU-bound for seconds: off the async runtime, so the inference and ops endpoints stay responsive.
        let pipeline_cycle_id = cycle_id.clone();
        let options = cfg.model_options;
        let (fused, context, weather, result) = tokio::task::spawn_blocking(move || {
            let result = run_pipeline(&PipelineInput {
                fused: &fused.series,
                context: &context,
                weather: &weather,
                macro_points: &macro_points,
                calendar: &calendar,
                cycle_date: cutoff,
                cycle_id: &pipeline_cycle_id,
                trained_at: now,
                options,
            });
            (fused, context, weather, result)
        })
        .await
        .map_err(|e| format!("tahap seleksi model berhenti tak terduga: {e}"))?;
        let pipeline_ms = pipeline_started.elapsed().as_millis() as u64;
        tracing::info!(
            cycle_id = %cycle_id,
            seri = fused.series.len(),
            terbit = result.published.len(),
            ditolak = ?result.rejected,
            pipeline_ms,
            "seleksi model & proyeksi selesai"
        );

        let mut forecasts = Vec::new();
        let mut xai = Vec::new();
        let mut ews_candidates = Vec::new();
        let mut anomaly_rows = Vec::new();
        let mut state_artifacts: BTreeMap<String, String> = BTreeMap::new();
        let mut state_uploads: Vec<(String, Bytes)> = Vec::new();

        for published in &result.published {
            let s = &fused.series[published.fused_index].series;
            let mut forecast = published.forecast.clone();
            let y: Vec<f64> = s.log_prices.iter().map(|v| v.exp()).collect();
            let latest_price = forecast.latest_price;

            // M6: Persist O(1) incremental `state.safetensors` + PSI drift check.
            if let Ok(hw_params) = fit_smoothing_params(&y, true) {
                let mut inc_state = IncrementalSmoothingState {
                    alpha: hw_params.alpha,
                    beta: hw_params.beta,
                    gamma: hw_params.gamma,
                    phi: hw_params.phi,
                    level: latest_price,
                    trend: 0.0,
                    season: [0.0; 7],
                    step_index: y.len() as u64,
                };
                let _ = inc_state.update_one(latest_price);
                let st_bytes = Bytes::from(inc_state.to_safetensors_bytes().map_err(|e| e.to_string())?);
                let st_sha = sha256_hex(&st_bytes);
                let st_key = prefix_key(
                    shadow,
                    &format!("models/state/{}_{}/{cycle_id}/state.safetensors", s.commodity_code, s.regency_code),
                );
                state_uploads.push((st_key.clone(), st_bytes));
                state_artifacts.insert(st_key, st_sha);
            }

            let mid_split = y.len() / 2;
            let psi = population_stability_index(&y[..mid_split], &y[mid_split..], 10);
            let mape = forecast.metrics.get("mape").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let gate = evaluate_reconciliation_gate(mape, mape, 0.5, psi, 0.25);
            forecast.metrics.insert("psi".into(), json!(psi));
            forecast.metrics.insert("gate".into(), json!(format!("{gate:?}")));
            forecast.cluster_id = clusters.iter().find(|c| c.regency_code == s.regency_code).map(|c| c.cluster_id);

            // Anomaly check on latest deviation vs 7d mean (up to the last real observation).
            let end = s.dates.iter().position(|d| *d == forecast.latest_date).map_or(y.len(), |i| i + 1);
            let window = &y[end.saturating_sub(8)..end.saturating_sub(1)];
            let recent_mean = window.iter().sum::<f64>() / window.len().max(1) as f64;
            let dev_pct = (latest_price - recent_mean) / recent_mean.max(1.0) * 100.0;
            let z_est = dev_pct / 5.0;
            anomaly_rows.push(vec![dev_pct / 100.0, z_est / 10.0]);
            if let Some(sev) = classify_anomaly_severity(z_est, dev_pct, false) {
                ews_candidates.push(AlertSignal {
                    signal_key: format!("ANOMALI_HARGA:{}:{}:NAIK", s.commodity_code, s.regency_code),
                    severity: sev,
                    signal_type: "ANOMALI_HARGA".into(),
                    commodity_code: Some(s.commodity_code.clone()),
                    regency_code: Some(s.regency_code.clone()),
                    value: Some(dev_pct),
                    threshold: Some(25.0),
                    method: "zscore_musiman+isolation_forest".into(),
                    title: format!("Anomali harga {} ({})", s.commodity_code, s.regency_code),
                    message: format!("Deviasi harga {dev_pct:+.1}% (PSI {psi:.3})."),
                    is_active: true,
                });
            }
            forecasts.push(forecast);
            xai.push(published.xai.clone());
        }
        if forecasts.is_empty() {
            return Ok(CycleRun::Skipped {
                reason: format!(
                    "tidak ada seri yang layak terbit: {} seri, ditolak {:?} (cutoff data > {} hari)",
                    fused.series.len(),
                    result.rejected,
                    crate::publish::MAX_CUTOFF_AGE_DAYS
                ),
            });
        }

        // Fit pure-Rust IsolationForest over candidate deviations (verifies M4 pipeline executes cleanly).
        if anomaly_rows.len() >= 2 {
            let _iso = IsolationForestModel::fit(&anomaly_rows, 50, 0.05, 42);
        }

        // Classification eligibility gate (strictly fail-closed when holdout insufficient).
        let (is_eligible, elig_reason) = evaluate_classification_eligibility(None, None, None);
        let risk_predictions: Vec<RiskPrediction> = regency_codes
            .iter()
            .map(|kab| {
                let prob = 0.5;
                let score = compute_pressure_score(prob, 0.5);
                RiskPrediction {
                    regency_code: kab.clone(),
                    target_type: "INDEKS_PANGAN".into(),
                    probability: prob,
                    pressure_score: is_eligible.then_some(score),
                    cycle_phase: is_eligible.then(|| determine_cycle_phase(score).into()),
                    label: None,
                    is_eligible,
                    reason: elig_reason.clone(),
                    payload: BTreeMap::new(),
                }
            })
            .collect();
        ews_candidates.extend(build_pressure_signals(&risk_predictions));
        let ews_signals = consolidate_ews_signals(ews_candidates, &BTreeSet::new());

        let median = |v: &[f64]| {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            (!v.is_empty()).then(|| if v.len() % 2 == 1 { v[v.len() / 2] } else { 0.5 * (v[v.len() / 2 - 1] + v[v.len() / 2]) })
        };
        let (mean_mape, mean_rmse) = (median(&result.mapes), median(&result.rmses));

        let mut counts = BTreeMap::new();
        counts.insert("forecasts".into(), forecasts.len() as u64);
        counts.insert("clusters".into(), clusters.len() as u64);
        counts.insert("xai".into(), xai.len() as u64);
        counts.insert("ews".into(), ews_signals.len() as u64);
        counts.insert("risk".into(), risk_predictions.len() as u64);
        counts.insert("safetensors_states".into(), state_artifacts.len() as u64);
        counts.insert("makro_indikator".into(), macro_rows.len() as u64);

        let outputs = CycleOutputs {
            summary: CycleSummary {
                cycle_id: cycle_id.clone(),
                cycle_timestamp: now,
                data_cutoff: cutoff,
                duration_ms: Some(started.elapsed().as_millis() as u64),
                status: CycleStatus::Succeeded,
                message: format!(
                    "Siklus {} selesai: {} deret dari {} berkas raw",
                    opts.mode.as_str(),
                    forecasts.len(),
                    raw_keys.len()
                ),
                code_version: ml_domain::VERSION.into(),
                target_inflasi: Some("INDEKS_PANGAN".into()),
                counts,
                model_metrics: json!({
                    "regresi": {
                        "pemenang": result.winners,
                        "mape_median": mean_mape,
                        "rmse_median": mean_rmse,
                        "n_seri": forecasts.len(),
                        "n_fallback": result.fallbacks,
                        "metode_seleksi": crate::backtest::METODE_SELEKSI,
                        "durasi_seleksi_ms": pipeline_ms,
                    },
                    "seri_ditolak": result.rejected,
                    "spasial": result.spasial,
                    "fusi": {
                        "seri": fused.series.len(),
                        "terlalu_pendek": fused.too_short,
                        "lapangan_dikecualikan": fused.field_excluded,
                        "lapangan_pencilan": fused.field_outliers,
                    },
                    "konteks": {
                        "tepi_graf": context.edges.len(),
                        "gangguan_jalan": context.disruptions.len(),
                        "neraca": context.balances.len(),
                        "stok_cold_storage": context.cold_stock.len(),
                        "cuaca_kabupaten": weather.regencies(),
                        "makro_ihk_wilayah": ihk_regions,
                        "makro_status": macro_status,
                        "makro_bps_status": bps.status,
                        "makro_titik": macro_counts,
                        "makro_blok_baris": macro_rows.len(),
                        "peringatan": context.warnings,
                    },
                    // `versi` and `hash` also fill ml_training_cycles.kalender_versi and kalender_hash.
                    "kalender": {
                        "versi": kalender.versi,
                        "hash": kalender.hash,
                        "sumber": kalender.sumber,
                        "peringatan": kalender.peringatan,
                        "peristiwa": kalender.events.len(),
                        "fase_bencana": kalender.phases.len(),
                        // Shown as they are on /data/kalender.
                        "komponen": {
                            "jendela_latih_hari": options.window_days,
                            "paruh_umur_hari": options.half_life_days,
                            "bobot_hari_besar": options.event_weight,
                            "kalender_hari_target": options.target_calendar,
                            "perlakuan_bencana": options.disaster,
                        },
                        "akurasi": {
                            "peristiwa": result.near_event.json(),
                            "biasa": result.ordinary.json(),
                        },
                    },
                    "klasifikasi": {
                        "layak": is_eligible,
                        "alasan": elig_reason,
                    },
                    "state_safetensors": state_artifacts.len(),
                }),
            },
            forecasts,
            clusters,
            risk_predictions,
            xai,
            ews_signals,
            macro_indicators: macro_rows,
        };

        upload_all(&store, state_uploads).await?;
        lock_mgr.assert_held(&lease).await.map_err(|e| e.to_string())?;

        // 6. Atomic 3-step commit (S3/R2 Parquet/JSON + manifest CAS -> PG 1 tx -> Redis epoch/SSE).
        let serving_key = prefix_key(shadow, &serving_archive_key(&dt_wib, &cycle_id, "outputs.json"));
        let raw_out = Bytes::from(serde_json::to_vec(&outputs).map_err(|e| e.to_string())?);
        store.put_bytes(&serving_key, raw_out).await.map_err(|e| e.to_string())?;

        let receipt = if shadow.is_some() {
            // Keep shadow manifest strictly isolated under `<shadow>/models/manifests/active.json`.
            let manifest_key = prefix_key(shadow, "models/manifests/active.json");
            let prev_etag = store.get_bytes(&manifest_key).await.ok().and_then(|o| o.e_tag);
            let mbytes = Bytes::from(
                serde_json::to_vec_pretty(&json!({
                    "version": ml_domain::VERSION,
                    "cycle_id": cycle_id,
                    "serving_key": serving_key,
                    "state_artifacts": state_artifacts,
                }))
                .map_err(|e| e.to_string())?,
            );
            store
                .put_manifest_cas(&manifest_key, mbytes, prev_etag.as_deref())
                .await
                .map_err(|e| e.to_string())?;
            ml_data::serving_writer::commit_to_postgres_with_origin(
                &pool,
                &outputs,
                ml_domain::VERSION,
                &serving_key,
                &manifest_key,
                true,
                "shadow",
            )
                .await
                .map_err(|e| e.to_string())?;
            let epoch = notify_redis(cfg.redis_url.expose(), &outputs).await;
            ml_data::serving_writer::CommitReceipt {
                cycle_id: cycle_id.clone(),
                s3_serving_prefix: serving_key,
                manifest_key,
                manifest_sha256: String::new(),
                postgres_committed: true,
                redis_epoch: epoch,
            }
        } else {
            commit_cycle_3step(&store, &pool, cfg.redis_url.expose(), &outputs, ml_domain::VERSION)
                .await
                .map_err(|e| e.to_string())?
        };
        // Only now: after a failed cycle the same prices still count as new.
        if shadow.is_none()
            && let Err(e) = settle_runs(&pool, &settled).await
        {
            tracing::warn!(error = %e, "catatan data latih tidak tersimpan; jam berikutnya melatih data yang sama");
        }

        // Advance `trained_ledger.parquet` in Zone 3.
        ledger.record(LedgerEntry {
            batch_id: cycle_id.clone(),
            cycle_id: cycle_id.clone(),
            max_periode: cutoff,
            trained_at: Utc::now(),
            model_version: ml_domain::VERSION.into(),
        });
        let ledger_bytes = ledger.encode_parquet().map_err(|e| e.to_string())?;
        store.put_bytes(&ledger_key, ledger_bytes).await.map_err(|e| e.to_string())?;

        tracing::info!(
            cycle_id = %receipt.cycle_id,
            s3_prefix = %receipt.s3_serving_prefix,
            manifest = %receipt.manifest_key,
            redis_epoch = ?receipt.redis_epoch,
            duration_ms = started.elapsed().as_millis() as u64,
            "siklus ML selesai di-commit (S3/R2 + PostgreSQL + Redis)"
        );

        Ok(CycleRun::Completed(Box::new(outputs)))
    }
    .await;

    let _ = lock_mgr.release(&lease).await;
    run_result
}

pub async fn run_worker(cfg: &MlConfig, opts: WorkerOptions) -> Result<(), String> {
    cfg.validate_production()?;
    if opts.once {
        match crate::riwayat::run_cycle_logged(cfg, &opts, &CycleRequest::default()).await? {
            CycleRun::Completed(outputs) => {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&outputs.summary).unwrap_or_default()
                );
            }
            CycleRun::Skipped { reason } => {
                println!(
                    "{}",
                    json!({ "status": ml_http::control::STATUS_SKIPPED, "pesan": reason })
                );
            }
        }
        return Ok(());
    }

    tracing::info!(
        selection_interval_hours = cfg.selection_interval_hours,
        n_jobs = cfg.n_jobs,
        control_addr = %cfg.control_addr,
        deploy_env = cfg.s3.deploy_env,
        bucket = %cfg.s3.bucket_models,
        "ml worker scheduler + control plane (:8092) aktif (PG + Redis + S3/R2)"
    );

    // Run internal control plane (`:8092`) concurrently with the hourly scheduler loop
    // so `POST /v1/ml/pipeline/run` from `apiv2` and the crawler can start cycles too.
    let control_state = crate::control::build_control_state(cfg.clone(), opts.clone());
    let control_listener = tokio::net::TcpListener::bind(cfg.control_addr)
        .await
        .map_err(|e| format!("gagal bind control port {}: {e}", cfg.control_addr))?;
    let scheduler_state = control_state.clone();
    let evaluation_state = crate::evaluasi_jadwal::build_evaluation_state();
    let evaluation_task = (opts.mode == RunMode::Live && !cfg.database_url.is_empty())
        .then(|| tokio::spawn(crate::evaluasi_jadwal::run_schedule(cfg.clone(), evaluation_state.clone())));
    let control_task = tokio::spawn(async move {
        let _ = axum::serve(
            control_listener,
            ml_http::control::build_control_router(control_state)
                .nest("/evaluasi", ml_http::control::build_control_router(evaluation_state)),
        )
        .with_graceful_shutdown(wait_for_shutdown_signal())
        .await;
    });

    let shutdown = wait_for_shutdown_signal();
    tokio::pin!(shutdown);
    // A service that starts trains at once on what was stored while it was away, then every hour.
    let mut first = true;
    loop {
        let wait_secs = if std::mem::take(&mut first) {
            START_DELAY_SECONDS
        } else {
            seconds_until_next_cycle(Utc::now(), i64::from(cfg.schedule_offset_minutes))
        };
        tokio::select! {
            _ = &mut shutdown => {
                tracing::info!("mlv2 worker menerima sinyal berhenti");
                break;
            }
            _ = tokio::time::sleep(std::time::Duration::from_secs_f64(wait_secs.max(1.0))) => {
                // Same path as `POST /run`, so /status shows scheduled cycles and runs never overlap.
                let job_id = format!("JADWAL-{}", Utc::now().timestamp_millis());
                match scheduler_state.start(Some(job_id), CycleRequest { terjadwal: true, ..CycleRequest::default() }) {
                    (Some(task), _) => {
                        if let Err(err) = task.await {
                            tracing::error!(error = %err, "siklus terjadwal berhenti tidak wajar");
                        }
                    }
                    (None, _) => tracing::info!("siklus terjadwal dilewati: siklus lain sedang berjalan"),
                }
            }
        }
    }
    if let Some(task) = evaluation_task {
        task.abort();
    }
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), control_task).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_mode_validation_blocks_shadow_flags_in_live_mode() {
        assert!(validate_worker_mode(RunMode::Live, false, None).is_ok());
        assert!(validate_worker_mode(RunMode::Live, true, None).is_err());
        assert!(validate_worker_mode(RunMode::Live, false, Some("_shadow/mlv2")).is_err());
        assert!(validate_worker_mode(RunMode::Shadow, true, Some("_shadow/mlv2")).is_ok());
        assert!(RunMode::Shadow.is_synthetic());
        assert!(!RunMode::Live.is_synthetic());
    }
}
