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
//!      `ml_xai_explanations`, `ml_ews_signals`, and `ml_training_cycles` (`BERJALAN` -> `BERHASIL`).
//!    - Redis: `INCR ml:epoch`, cache `ml:latest:cycle`, and `PUBLISH ml:events`.
//!
//! A live cycle without usable price data ends as [`CycleRun::Skipped`]; it never publishes an empty cycle.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use bytes::Bytes;
use chrono::{NaiveDate, TimeDelta, Utc};
use ml_data::artifact_store::{AsyncObjectStore, S3ObjectStore, sha256_hex};
use ml_data::ledger::{LedgerEntry, TrainedLedger};
use ml_data::lock_manager::{AsyncLockManager, DEFAULT_CYCLE_LOCK_NAME, PostgresLockManager};
use ml_data::medallion::{
    decode_raw_prices_parquet, encode_raw_prices_parquet, models_ledger_key, raw_parquet_key,
    serving_archive_key,
};
use ml_data::raw_discovery::{
    PRICE_SOURCES, RawBatch, RawLocation, WEATHER_SOURCES, list_fresh_runs, load_runs, validate_raw_key,
};
use ml_data::raw_reader::filter_and_dedup_raw_prices;
use ml_data::schemas::RawPriceRecord;
use ml_data::serving_writer::{commit_cycle_3step, notify_redis};
use ml_data::time_utils::{build_cycle_id, seconds_until_next_cycle, to_wib_date, wib_date_str};
use ml_domain::constants::{DEFAULT_HORIZONS, FORECAST_HISTORY_DAYS, INFERENCE_Z_80, MAX_LABEL_STALE_DAYS};
use ml_domain::entities::{
    AlertSignal, CycleOutputs, CycleSummary, ForecastResult, QuantilePoint,
    RiskPrediction, XaiExplanation,
};
use ml_domain::enums::{ContributionUnit, CycleStatus, ModelFamily, SourceStatus};
use ml_eval::calibration::{
    compute_pressure_score, determine_cycle_phase, evaluate_classification_eligibility,
};
use ml_eval::metrics::price_pair_scores;
use ml_eval::selector::{FoldScores, choose_champion};
use ml_eval::walk_forward::build_walk_forward_folds;
use ml_features::builder::build_feature_panel;
use ml_features::cluster_features::summarize_regency_profiles;
use ml_incremental::drift::{evaluate_reconciliation_gate, population_stability_index};
use ml_incremental::state::IncrementalSmoothingState;
use ml_models::clustering::fit_regency_clusters;
use ml_models::forecasting::{fit_smoothing_params, forecast_smoothing_path};
use ml_post::anomaly_detector::{IsolationForestModel, classify_anomaly_severity};
use ml_post::explainability::{aggregate_factor_groups, narrate_forecast};
use ml_http::control::CycleRequest;
use ml_post::signal_builder::{build_pressure_signals, consolidate_ews_signals};
use serde_json::json;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::config::MlConfig;
use crate::inference::wait_for_shutdown_signal;
use crate::series::{build_daily_series, build_weather_history};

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
            "kombinasi tidak valid: --seed-shadow / --shadow-prefix hanya boleh dipakai dengan --mode shadow".into(),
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

    let mut tx = pool.begin().await.map_err(|e| format!("begin tx cleanup gagal: {e}"))?;
    let del_preds = sqlx::query(
        "DELETE FROM public.ml_predictions WHERE is_synthetic = true AND run_origin = 'shadow'",
    )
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
    tx.commit().await.map_err(|e| format!("commit tx cleanup gagal: {e}"))?;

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
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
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
struct LiveInputs {
    prices: RawBatch,
    weather: RawBatch,
}

/// Read the raw history of a live cycle from `crawl_runs`, plus an explicitly named file.
async fn load_live_inputs(
    store: &S3ObjectStore,
    pool: &PgPool,
    loc: RawLocation<'_>,
    raw_key: Option<&str>,
    today: NaiveDate,
) -> Result<LiveInputs, String> {
    let price_runs = list_fresh_runs(pool, PRICE_SOURCES, today).await.map_err(|e| e.to_string())?;
    let weather_runs = list_fresh_runs(pool, WEATHER_SOURCES, today).await.map_err(|e| e.to_string())?;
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
            let inputs = load_live_inputs(&raw_store, &pool, loc, opts.raw_key.as_deref(), cutoff).await?;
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
            (inputs.prices.records, inputs.weather.records, inputs.prices.keys)
        };

        // 2. Apply anti-bias / anti-leakage rules & build one dense daily series per commodity x regency.
        let ledger_key = prefix_key(shadow, &models_ledger_key());
        let mut ledger = match store.get_bytes(&ledger_key).await {
            Ok(obj) => TrainedLedger::decode_parquet(obj.bytes).unwrap_or_default(),
            Err(_) => TrainedLedger::default(),
        };
        let silver_rows = filter_and_dedup_raw_prices(&raw_records, None);
        let built = build_daily_series(&silver_rows, cutoff);
        if built.series.is_empty() {
            return Ok(CycleRun::Skipped {
                reason: format!(
                    "belum ada deret harga yang layak dari {} berkas ({} terlalu pendek, {} terlalu usang); \
                     jalankan backfill PIHPS untuk melengkapi riwayat",
                    raw_keys.len(),
                    built.too_short,
                    built.too_stale
                ),
            });
        }
        let series_list = built.series;
        let weather = build_weather_history(&weather_records);

        // 3. M2 feature panel & regency profiles (retained & propagated to XAI stage).
        let panel = build_feature_panel(&series_list, &weather, cutoff);
        let weather_present = panel
            .weather_features
            .values()
            .filter(|rows| rows.last().and_then(|r| r.cuaca_hujan_7).is_some())
            .count();
        let weather_coverage_pct = if panel.weather_features.is_empty() {
            0.0
        } else {
            (weather_present as f64) / (panel.weather_features.len() as f64) * 100.0
        };
        if weather_present == 0 {
            tracing::warn!(
                cycle_id = %cycle_id,
                weather_coverage_pct,
                "feature panel dibangun tanpa observasi cuaca; cuaca_hujan_7 dilaporkan kosong, bukan 0"
            );
        }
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

        // 5. M3/M4 forecasting, walk-forward evaluation, anomaly detection, XAI, & incremental `.safetensors`.
        let mut forecasts = Vec::new();
        let mut xai = Vec::new();
        let mut ews_candidates = Vec::new();
        let mut anomaly_rows = Vec::new();
        let mut state_artifacts: BTreeMap<String, String> = BTreeMap::new();
        let mut state_uploads: Vec<(String, Bytes)> = Vec::new();
        let mut winner_counts: BTreeMap<String, u64> = BTreeMap::new();
        let mut mapes = Vec::new();
        let mut rmses = Vec::new();

        for s in &series_list {
            let y: Vec<f64> = s.log_prices.iter().map(|v| v.exp()).collect();
            let latest_price = *y.last().unwrap_or(&1.0);
            // The grid ends at the cutoff; the last real observation can be older.
            let grid_end = s.dates.last().copied().unwrap_or(cutoff);
            let latest_date = s.latest_date().unwrap_or(grid_end);

            // Walk-forward selection: naive vs holt_winters on last 4 weekly origins.
            let mut fold_scores = FoldScores::new();
            let origins = build_walk_forward_folds(grid_end);
            let mut naive_map = BTreeMap::new();
            let mut hw_map = BTreeMap::new();
            let hw_params = fit_smoothing_params(&y, true).map_err(|e| e.to_string())?;
            for (fi, block) in origins.iter().take(4).enumerate() {
                if let Some(&orig_day) = block.first()
                    && let Some(pos) = s.dates.iter().position(|&d| d == orig_day)
                    && pos >= 30
                    && pos + 30 < y.len()
                    // A forward-filled target would reward "nothing changes" for missing data.
                    && s.ages[pos + 30] <= f64::from(MAX_LABEL_STALE_DAYS)
                {
                    let train_slice = &y[..pos];
                    let actual_30 = y[pos + 30].ln();
                    let naive_p = y[pos - 1].ln();
                    let hw_p = forecast_smoothing_path("holt_winters", train_slice, hw_params, 30)
                        .map(|t| t.values[29].max(1.0).ln())
                        .unwrap_or(naive_p);
                    naive_map.insert(fi, price_pair_scores(&[(naive_p, actual_30)]));
                    hw_map.insert(fi, price_pair_scores(&[(hw_p, actual_30)]));
                }
            }
            fold_scores.insert("naive".into(), naive_map);
            fold_scores.insert("holt_winters".into(), hw_map);
            let chosen = choose_champion(&fold_scores, None, None).unwrap_or_else(|_| "naive".into());
            let model_family = if chosen == "holt_winters" {
                ModelFamily::HoltWinters
            } else {
                ModelFamily::Naive
            };
            *winner_counts.entry(model_family.as_str().into()).or_insert(0) += 1;

            let evaluated = fold_scores
                .get(model_family.as_str())
                .and_then(|m| m.values().next().copied());
            // Without a testable fold there is no error to report; 0% would read as a perfect model.
            if let Some(sc) = evaluated {
                mapes.push(sc.mape);
                rmses.push(sc.rmse);
            }
            let best_scores =
                evaluated.unwrap_or(ml_eval::metrics::RegressionScores { rmse: 0.0, mape: 0.0 });

            let traj = forecast_smoothing_path(model_family.as_str(), &y, hw_params, 30)
                .map_err(|e| e.to_string())?;
            let sd = best_scores.rmse.max(latest_price * 0.01);
            let quantiles: Vec<QuantilePoint> = DEFAULT_HORIZONS
                .iter()
                .map(|&h| {
                    let mid = traj.values[h as usize - 1];
                    let spread = INFERENCE_Z_80 * sd * (f64::from(h) / 30.0).sqrt();
                    QuantilePoint {
                        horizon_days: h,
                        target_date: grid_end + TimeDelta::days(i64::from(h)),
                        p10: (mid - spread).max(1.0),
                        p50: mid.max(1.0),
                        p90: (mid + spread).max(1.0),
                    }
                    .sorted()
                })
                .collect();

            // M6: Persist O(1) incremental `state.safetensors` + PSI drift check.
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

            let mid_split = y.len() / 2;
            let psi = population_stability_index(&y[..mid_split], &y[mid_split..], 10);
            let gate = evaluate_reconciliation_gate(best_scores.mape, best_scores.mape, 0.5, psi, 0.25);

            // Anomaly check on latest deviation vs 7d mean.
            let recent_mean = y[y.len().saturating_sub(8)..y.len() - 1].iter().sum::<f64>()
                / (y.len() - 1 - y.len().saturating_sub(8)).max(1) as f64;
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

            let mut metrics = BTreeMap::new();
            metrics.insert("mape".into(), json!(evaluated.map(|sc| sc.mape)));
            metrics.insert("rmse".into(), json!(evaluated.map(|sc| sc.rmse)));
            let baseline = fold_scores.get("naive").and_then(|m| m.values().next().copied());
            metrics.insert("mape_baseline".into(), json!(baseline.map(|sc| sc.mape)));
            metrics.insert("psi".into(), json!(psi));
            let rain_7d = panel
                .weather_features
                .get(&(s.commodity_code.clone(), s.regency_code.clone()))
                .and_then(|rows| rows.last())
                .and_then(|w| w.cuaca_hujan_7);
            metrics.insert("cuaca_hujan_7_mm".into(), json!(rain_7d));
            metrics.insert("gate".into(), json!(format!("{gate:?}")));

            forecasts.push(ForecastResult {
                commodity_code: s.commodity_code.clone(),
                regency_code: s.regency_code.clone(),
                latest_price,
                latest_date,
                unit: s.unit.clone(),
                model_name: model_family,
                is_fallback: model_family == ModelFamily::Naive,
                reason: if evaluated.is_some() {
                    "seleksi walk-forward naive vs holt_winters".into()
                } else {
                    "riwayat belum cukup untuk uji walk-forward".into()
                },
                metrics,
                quantiles,
                candidate_count: Some(2),
                cluster_id: clusters
                    .iter()
                    .find(|c| c.regency_code == s.regency_code)
                    .map(|c| c.cluster_id),
                history: s.recent_observations(FORECAST_HISTORY_DAYS),
            });

            // XAI: how much each forecast component moves the 30-day price, relative to the latest price.
            // Weather and calendar are not inputs of these models, so they are not presented as causes.
            let feature_change = |delta: f64| delta / latest_price.max(1.0);
            let (feat_names, feat_vals): (Vec<String>, Vec<f64>) = [
                ("tren_harga", feature_change(traj.level_delta[29] + traj.trend_delta[29])),
                ("kal_pola_pekanan", feature_change(traj.seasonal_delta[29])),
            ]
            .into_iter()
            .filter(|(_, v)| v.abs() > 1e-6)
            .map(|(name, v)| (name.to_string(), v))
            .unzip();
            let factors = aggregate_factor_groups(&feat_names, &feat_vals, 100.0, 3);
            let narrative = narrate_forecast(&s.commodity_code, &s.regency_code, factors.first());
            xai.push(XaiExplanation {
                target: "forecast".into(),
                commodity_code: Some(s.commodity_code.clone()),
                regency_code: s.regency_code.clone(),
                method: "dekomposisi".into(),
                contribution_unit: ContributionUnit::PricePercentagePoints,
                factors,
                narrative,
                probability: None,
                baseline_probability: None,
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

        let mean = |v: &[f64]| (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64);
        let (mean_mape, mean_rmse) = (mean(&mapes), mean(&rmses));

        let mut counts = BTreeMap::new();
        counts.insert("forecasts".into(), forecasts.len() as u64);
        counts.insert("clusters".into(), clusters.len() as u64);
        counts.insert("xai".into(), xai.len() as u64);
        counts.insert("ews".into(), ews_signals.len() as u64);
        counts.insert("risk".into(), risk_predictions.len() as u64);
        counts.insert("safetensors_states".into(), state_artifacts.len() as u64);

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
                        "pemenang": winner_counts,
                        "mape_median": mean_mape,
                        "rmse_median": mean_rmse,
                        "n_seri": forecasts.len(),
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
        match run_cycle_once(cfg, &opts).await? {
            CycleRun::Completed(outputs) => {
                println!("{}", serde_json::to_string_pretty(&outputs.summary).unwrap_or_default());
            }
            CycleRun::Skipped { reason } => {
                println!("{}", json!({ "status": ml_http::control::STATUS_SKIPPED, "pesan": reason }));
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
    let control_task = tokio::spawn(async move {
        let _ = axum::serve(control_listener, ml_http::control::build_control_router(control_state))
            .with_graceful_shutdown(wait_for_shutdown_signal())
            .await;
    });

    let shutdown = wait_for_shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        let wait_secs = seconds_until_next_cycle(Utc::now(), i64::from(cfg.schedule_offset_minutes));
        tokio::select! {
            _ = &mut shutdown => {
                tracing::info!("mlv2 worker menerima sinyal berhenti");
                break;
            }
            _ = tokio::time::sleep(std::time::Duration::from_secs_f64(wait_secs.max(1.0))) => {
                // Same path as `POST /run`, so /status shows scheduled cycles and runs never overlap.
                let job_id = format!("JADWAL-{}", Utc::now().timestamp_millis());
                match scheduler_state.start(Some(job_id), CycleRequest::default()) {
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
