//! Atomic 3-step serving writer for `mlv2` (ZERO MongoDB):
//!
//! 1. **S3/MinIO cold archive:** write cycle outputs + atomic `models/manifests/active.json` (ETag CAS).
//! 2. **PostgreSQL hot serving (single tx):** insert predictions, clusters, XAI, inflation signals,
//!    EWS signals, BPS macro indicators, and atomically mark `ml_training_cycles.status`
//!    (`BERJALAN` -> `BERHASIL`/`SEBAGIAN`).
//! 3. **Redis / Valkey (graceful degradation):** `INCR ml:epoch`, cache latest cycle snapshot,
//!    and `PUBLISH ml:events` for SSE streams in `apiv2`.

use std::collections::BTreeMap;

use bytes::Bytes;
use chrono::{NaiveDate, TimeDelta, Utc};
use ml_domain::constants::HOT_WINDOW_DAYS;
use ml_domain::entities::{CycleOutputs, MacroIndicatorRow};
use ml_domain::enums::CycleStatus;
use ml_domain::errors::DomainError;
use redis::AsyncCommands;
use serde::Serialize;
use sqlx::PgPool;

use crate::artifact_store::{AsyncObjectStore, sha256_hex};
use crate::medallion::{models_active_manifest_key, models_ledger_key, serving_archive_key};
use crate::registry_sync::sync_registry;
use crate::schemas::ActiveManifest;
use crate::time_utils::wib_date_str;

pub const REDIS_EPOCH_KEY: &str = "ml:epoch";
pub const REDIS_LATEST_CYCLE_KEY: &str = "ml:latest:cycle";
pub const REDIS_EVENTS_CHANNEL: &str = "ml:events";
pub const REDIS_LATEST_TTL_SECS: u64 = 3600;

/// Commit receipt detailing where each layer recorded the promoted cycle.
#[derive(Debug, Clone, Serialize)]
pub struct CommitReceipt {
    pub cycle_id: String,
    pub s3_serving_prefix: String,
    pub manifest_key: String,
    pub manifest_sha256: String,
    pub postgres_committed: bool,
    pub redis_epoch: Option<u64>,
}

/// Write cold archive artifacts to S3 and promote `models/manifests/active.json` via ETag CAS.
pub async fn archive_to_s3(
    store: &dyn AsyncObjectStore,
    outputs: &CycleOutputs,
    model_version: &str,
) -> Result<(String, String, String), DomainError> {
    let dt_wib = wib_date_str(outputs.summary.cycle_timestamp);
    let cycle_id = &outputs.summary.cycle_id;
    let payload_key = serving_archive_key(&dt_wib, cycle_id, "outputs.json");
    let serving_prefix = serving_archive_key(&dt_wib, cycle_id, "");

    let payload_bytes = Bytes::from(
        serde_json::to_vec(outputs)
            .map_err(|e| DomainError::Storage(format!("gagal serialize cycle outputs: {e}")))?,
    );
    let payload_sha = sha256_hex(&payload_bytes);
    store.put_bytes(&payload_key, payload_bytes).await?;

    let manifest_key = models_active_manifest_key();
    let (prev_version, expected_etag) = match store.get_bytes(&manifest_key).await {
        Ok(obj) => {
            let prev: Option<ActiveManifest> = serde_json::from_slice(&obj.bytes).ok();
            (prev.map(|m| m.version), obj.e_tag)
        }
        Err(_) => (None, None),
    };

    let manifest = ActiveManifest {
        version: model_version.into(),
        cycle_id: cycle_id.clone(),
        updated_at: Utc::now(),
        serving_prefix: serving_prefix.clone(),
        ledger_key: models_ledger_key(),
        model_keys: outputs
            .forecasts
            .iter()
            .map(|f| f.model_name.as_str().to_string())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        artifact_sha256: BTreeMap::from([(payload_key, payload_sha)]),
        previous_version: prev_version,
    };

    let manifest_bytes = Bytes::from(
        serde_json::to_vec_pretty(&manifest)
            .map_err(|e| DomainError::Storage(format!("gagal serialize active manifest: {e}")))?,
    );
    let manifest_sha = sha256_hex(&manifest_bytes);
    store
        .put_manifest_cas(&manifest_key, manifest_bytes, expected_etag.as_deref())
        .await?;

    Ok((serving_prefix, manifest_key, manifest_sha))
}

/// Persist one cycle atomically inside a single PostgreSQL transaction (live origin).
pub async fn commit_to_postgres(
    pool: &PgPool,
    outputs: &CycleOutputs,
    model_version: &str,
    s3_serving_prefix: &str,
    manifest_uri: &str,
) -> Result<(), DomainError> {
    commit_to_postgres_with_origin(
        pool,
        outputs,
        model_version,
        s3_serving_prefix,
        manifest_uri,
        false,
        "live",
    )
    .await
}

/// Persist one cycle atomically with explicit `is_synthetic` and `run_origin` (`'live' | 'shadow'`).
///
/// Readers filtering on `status IN ('BERHASIL', 'SEBAGIAN') AND NOT is_synthetic` never observe
/// a half-written or synthetic cycle.
#[allow(clippy::too_many_arguments)]
pub async fn commit_to_postgres_with_origin(
    pool: &PgPool,
    outputs: &CycleOutputs,
    model_version: &str,
    s3_serving_prefix: &str,
    manifest_uri: &str,
    is_synthetic: bool,
    run_origin: &str,
) -> Result<(), DomainError> {
    if !matches!(run_origin, "live" | "shadow") {
        return Err(DomainError::InvalidPayload(format!(
            "run_origin tidak valid: {run_origin} (harus 'live' atau 'shadow')"
        )));
    }
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| DomainError::Storage(format!("gagal mulai tx PG serving: {e}")))?;

    let s = &outputs.summary;
    let status_str = match s.status {
        CycleStatus::Running => "BERJALAN",
        CycleStatus::Succeeded => "BERHASIL",
        CycleStatus::Partial => "SEBAGIAN",
        CycleStatus::Failed => "GAGAL",
    };

    // 1. Insert cycle header initially as BERJALAN (idempotent upsert for same cycle_id).
    sqlx::query(
        r#"
        INSERT INTO ml_training_cycles (
            cycle_id, cycle_timestamp, data_cutoff, duration_ms, status, pesan, versi_kode,
            target_inflasi, jumlah, model_metrics, s3_serving_prefix, manifest_uri,
            is_synthetic, run_origin, kalender_versi, kalender_hash, updated_at
        ) VALUES ($1, $2, $3, $4, 'BERJALAN', $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, now())
        ON CONFLICT (cycle_id) DO UPDATE
        SET status = 'BERJALAN',
            duration_ms = EXCLUDED.duration_ms,
            pesan = EXCLUDED.pesan,
            model_metrics = EXCLUDED.model_metrics,
            s3_serving_prefix = EXCLUDED.s3_serving_prefix,
            manifest_uri = EXCLUDED.manifest_uri,
            is_synthetic = EXCLUDED.is_synthetic,
            run_origin = EXCLUDED.run_origin,
            kalender_versi = EXCLUDED.kalender_versi,
            kalender_hash = EXCLUDED.kalender_hash,
            updated_at = now()
        "#,
    )
    .bind(&s.cycle_id)
    .bind(s.cycle_timestamp)
    .bind(s.data_cutoff)
    .bind(s.duration_ms.map(|v| v as i64))
    .bind(&s.message)
    .bind(&s.code_version)
    .bind(&s.target_inflasi)
    .bind(serde_json::to_value(&s.counts).unwrap_or_default())
    .bind(&s.model_metrics)
    .bind(s3_serving_prefix)
    .bind(manifest_uri)
    .bind(is_synthetic)
    .bind(run_origin)
    .bind(
        s.model_metrics
            .pointer("/kalender/versi")
            .and_then(serde_json::Value::as_i64),
    )
    .bind(
        s.model_metrics
            .pointer("/kalender/hash")
            .and_then(serde_json::Value::as_str),
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| DomainError::Storage(format!("gagal upsert ml_training_cycles: {e}")))?;

    // A second run inside the same hour reuses `cycle_id`: replace its rows instead of duplicating them.
    for sql in [
        "DELETE FROM ml_predictions WHERE cycle_id = $1",
        "DELETE FROM region_clusters WHERE cycle_id = $1",
        "DELETE FROM ml_macro_indicators WHERE cycle_id = $1",
    ] {
        sqlx::query(sql)
            .bind(&s.cycle_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal mengganti hasil siklus yang sama: {e}")))?;
    }

    // 2. Forecasts -> existing `ml_predictions` table (`parquet_version` is VARCHAR(64), full S3 path lives in `ml_training_cycles.s3_serving_prefix`).
    let short_parquet_version = if s3_serving_prefix.len() <= 64 {
        s3_serving_prefix
    } else {
        s.cycle_id.as_str()
    };
    for fc in &outputs.forecasts {
        for q in &fc.quantiles {
            sqlx::query(
                r#"
                INSERT INTO ml_predictions (
                    cycle_id, kode_bps, komoditas_kode, periode, horizon_hari, task_type,
                    yhat, yhat_lower, yhat_upper, model_family, model_version, parquet_version,
                    is_synthetic, run_origin
                ) VALUES ($1, $2, $3, $4, $5, 'FORECAST', $6, $7, $8, $9, $10, $11, $12, $13)
                "#,
            )
            .bind(&s.cycle_id)
            .bind(&fc.regency_code)
            .bind(&fc.commodity_code)
            .bind(q.target_date)
            .bind(q.horizon_days as i32)
            .bind(q.p50)
            .bind(q.p10)
            .bind(q.p90)
            .bind(fc.model_name.as_str())
            .bind(model_version)
            .bind(short_parquet_version)
            .bind(is_synthetic)
            .bind(run_origin)
            .execute(&mut *tx)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal insert ml_predictions: {e}")))?;
        }
    }

    write_forecast_series(&mut tx, outputs).await?;

    // Winners of a live cycle reach the model registry in the same transaction; synthetic data never does.
    if !is_synthetic && run_origin == "live" {
        let report = sync_registry(&mut tx, outputs).await?;
        tracing::info!(
            cycle_id = %s.cycle_id,
            model = report.model,
            prediksi = report.prediksi,
            dihapus = report.dihapus,
            dilewati = ?report.dilewati,
            "registri model disinkronkan dari siklus ML"
        );
    }

    // 3. Clusters -> existing `region_clusters` table.
    for cl in &outputs.clusters {
        sqlx::query(
            r#"
            INSERT INTO region_clusters (
                cycle_id, kode_bps, periode, cluster_id, cluster_label,
                centroid_distance, feature_summary, model_version
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
        )
        .bind(&s.cycle_id)
        .bind(&cl.regency_code)
        .bind(s.data_cutoff)
        .bind(cl.cluster_id as i32)
        .bind(&cl.cluster_label)
        .bind(cl.centroid_distance)
        .bind(serde_json::json!({
            "volatility_score": cl.volatility_score,
            "climate_exposure_score": cl.climate_exposure_score,
        }))
        .bind(model_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal insert region_clusters: {e}")))?;
    }

    // 4. Risk / inflation signals.
    for r in &outputs.risk_predictions {
        sqlx::query(
            r#"
            INSERT INTO ml_inflasi_signals (
                cycle_id, cycle_timestamp, wilayah_kode, periode, target, kelas,
                probabilitas, skor_tekanan, siklus, layak, alasan
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            ON CONFLICT (cycle_id, wilayah_kode) DO UPDATE
            SET probabilitas = EXCLUDED.probabilitas,
                skor_tekanan = EXCLUDED.skor_tekanan,
                layak = EXCLUDED.layak,
                alasan = EXCLUDED.alasan
            "#,
        )
        .bind(&s.cycle_id)
        .bind(s.cycle_timestamp)
        .bind(&r.regency_code)
        .bind(s.data_cutoff)
        .bind(&r.target_type)
        .bind(&r.label)
        .bind(r.probability)
        .bind(r.pressure_score)
        .bind(&r.cycle_phase)
        .bind(r.is_eligible)
        .bind(&r.reason)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal insert ml_inflasi_signals: {e}")))?;
    }

    // 5. XAI explanations (JSONB factors).
    for x in &outputs.xai {
        let unit = serde_json::to_value(x.contribution_unit)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "poin_persen_harga".into());
        sqlx::query(
            r#"
            INSERT INTO ml_xai_explanations (
                cycle_id, cycle_timestamp, target, komoditas_kode, wilayah_kode,
                metode, satuan_kontribusi, faktor, narasi, probabilitas, probabilitas_dasar
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            ON CONFLICT (cycle_id, target, komoditas_kode, wilayah_kode) DO UPDATE
            SET faktor = EXCLUDED.faktor, narasi = EXCLUDED.narasi
            "#,
        )
        .bind(&s.cycle_id)
        .bind(s.cycle_timestamp)
        .bind(&x.target)
        .bind(x.commodity_code.as_deref().unwrap_or(""))
        .bind(&x.regency_code)
        .bind(&x.method)
        .bind(&unit)
        .bind(serde_json::to_value(&x.factors).unwrap_or_default())
        .bind(&x.narrative)
        .bind(x.probability)
        .bind(x.baseline_probability)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal insert ml_xai_explanations: {e}")))?;
    }

    // 6. EWS signals.
    for sig in &outputs.ews_signals {
        sqlx::query(
            r#"
            INSERT INTO ml_ews_signals (
                cycle_id, cycle_timestamp, sinyal_kunci, severity, jenis,
                komoditas_kode, kabupaten_kode, nilai, ambang, metode, judul, pesan, aktif
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
            ON CONFLICT (cycle_id, sinyal_kunci) DO UPDATE
            SET severity = EXCLUDED.severity, nilai = EXCLUDED.nilai, aktif = EXCLUDED.aktif
            "#,
        )
        .bind(&s.cycle_id)
        .bind(s.cycle_timestamp)
        .bind(&sig.signal_key)
        .bind(sig.severity.as_str())
        .bind(&sig.signal_type)
        .bind(&sig.commodity_code)
        .bind(&sig.regency_code)
        .bind(sig.value)
        .bind(sig.threshold)
        .bind(&sig.method)
        .bind(&sig.title)
        .bind(&sig.message)
        .bind(sig.is_active)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal insert ml_ews_signals: {e}")))?;
    }

    write_macro_indicators(&mut tx, outputs).await?;

    // 7. Atomically promote cycle status inside the same transaction.
    sqlx::query("UPDATE ml_training_cycles SET status = $2, updated_at = now() WHERE cycle_id = $1")
        .bind(&s.cycle_id)
        .bind(status_str)
        .execute(&mut *tx)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal promosi status siklus: {e}")))?;

    tx.commit()
        .await
        .map_err(|e| DomainError::Storage(format!("gagal commit tx PG serving: {e}")))?;

    Ok(())
}

/// Persist the last real price, model choice and errors of every series (`ml_forecast_series`).
///
/// An image rolled out before its migration must still publish the cycle, so a missing table is only reported.
async fn write_forecast_series(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    outputs: &CycleOutputs,
) -> Result<(), DomainError> {
    let storage =
        |what: &str, e: sqlx::Error| DomainError::Storage(format!("gagal {what} ml_forecast_series: {e}"));
    let ready: bool = sqlx::query_scalar("SELECT to_regclass('public.ml_forecast_series') IS NOT NULL")
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| storage("memeriksa", e))?;
    if !ready {
        tracing::warn!("tabel ml_forecast_series belum ada; jalankan migrasi 000143");
        return Ok(());
    }

    // Columns of migration 000147; an older schema still gets the base columns.
    let detailed: bool = sqlx::query_scalar(
        r#"
        SELECT COUNT(*) = 5 FROM information_schema.columns
        WHERE table_schema = 'public' AND table_name = 'ml_forecast_series'
          AND column_name IN ('model_terpilih', 'seri_sumber', 'kartu_kendala', 'peringatan', 'cutoff_data')
        "#,
    )
    .fetch_one(&mut **tx)
    .await
    .map_err(|e| storage("memeriksa kolom", e))?;

    let cycle_id = &outputs.summary.cycle_id;
    sqlx::query("DELETE FROM ml_forecast_series WHERE cycle_id = $1")
        .bind(cycle_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| storage("mengganti", e))?;
    for fc in &outputs.forecasts {
        let metric = |key: &str| {
            fc.metrics
                .get(key)
                .and_then(serde_json::Value::as_f64)
                .filter(|v| v.is_finite() && *v >= 0.0)
        };
        let json_or = |v: &serde_json::Value, object: bool| {
            let ok = if object { v.is_object() } else { v.is_array() };
            if ok {
                v.clone()
            } else if object {
                serde_json::json!({})
            } else {
                serde_json::json!([])
            }
        };
        let base = if detailed {
            r#"
            INSERT INTO ml_forecast_series (
                cycle_id, kode_bps, komoditas_kode, harga_terakhir, tanggal_terakhir, satuan, model_nama,
                is_fallback, alasan, n_kandidat, mape, rmse, mape_baseline, psi, riwayat,
                model_terpilih, seri_sumber, kartu_kendala, peringatan, cutoff_data
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20)
            "#
        } else {
            r#"
            INSERT INTO ml_forecast_series (
                cycle_id, kode_bps, komoditas_kode, harga_terakhir, tanggal_terakhir, satuan, model_nama,
                is_fallback, alasan, n_kandidat, mape, rmse, mape_baseline, psi, riwayat
            ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
            "#
        };
        let mut q = sqlx::query(base)
            .bind(cycle_id)
            .bind(&fc.regency_code)
            .bind(&fc.commodity_code)
            .bind(fc.latest_price)
            .bind(fc.latest_date)
            .bind(&fc.unit)
            .bind(fc.model_name.as_str())
            .bind(fc.is_fallback)
            .bind(&fc.reason)
            .bind(fc.candidate_count.map(|n| n as i32))
            .bind(metric("mape"))
            .bind(metric("rmse"))
            .bind(metric("mape_baseline"))
            .bind(
                fc.metrics
                    .get("psi")
                    .and_then(serde_json::Value::as_f64)
                    .filter(|v| v.is_finite()),
            )
            .bind(serde_json::to_value(&fc.history).unwrap_or_else(|_| serde_json::json!([])));
        if detailed {
            q = q
                .bind(json_or(&fc.detail.model_terpilih, true))
                .bind(json_or(&fc.detail.seri_sumber, true))
                .bind(json_or(&fc.detail.kartu_kendala, false))
                .bind(json_or(&fc.detail.peringatan, false))
                .bind(fc.detail.cutoff_data);
        }
        q.execute(&mut **tx).await.map_err(|e| storage("insert", e))?;
    }
    // Cycles run hourly and repeat almost the same history; only the newest one of each origin is read.
    sqlx::query(
        r#"
        UPDATE ml_forecast_series f SET riwayat = '[]'::jsonb
        FROM ml_training_cycles lama, ml_training_cycles baru
        WHERE baru.cycle_id = $1
          AND lama.cycle_id = f.cycle_id
          AND lama.run_origin = baru.run_origin
          AND lama.cycle_timestamp < baru.cycle_timestamp
          AND f.riwayat <> '[]'::jsonb
        "#,
    )
    .bind(cycle_id)
    .execute(&mut **tx)
    .await
    .map_err(|e| storage("merapikan riwayat", e))?;
    if detailed {
        // The 90-day source split repeats just as much; model choice and cards stay for the audit trail.
        sqlx::query(
            r#"
            UPDATE ml_forecast_series f SET seri_sumber = '{}'::jsonb
            FROM ml_training_cycles lama, ml_training_cycles baru
            WHERE baru.cycle_id = $1
              AND lama.cycle_id = f.cycle_id
              AND lama.run_origin = baru.run_origin
              AND lama.cycle_timestamp < baru.cycle_timestamp
              AND f.seri_sumber <> '{}'::jsonb
            "#,
        )
        .bind(cycle_id)
        .execute(&mut **tx)
        .await
        .map_err(|e| storage("merapikan seri_sumber", e))?;
    }
    Ok(())
}

/// Whether a macro row fits the columns of `ml_macro_indicators` (migration 000135).
fn macro_row_fits(r: &MacroIndicatorRow) -> bool {
    let within = |s: &str, max: usize| !s.is_empty() && s.chars().count() <= max;
    within(&r.domain, 32)
        && within(&r.indikator, 120)
        && within(&r.wilayah_kode, 16)
        && r.satuan.chars().count() <= 32
        && within(&r.sumber, 32)
        && r.nilai.is_finite()
}

/// Persist the BPS indicators the cycle read (`ml_macro_indicators`, the cycle's macro block) in one statement.
/// Rows are removed with their cycle (`ON DELETE CASCADE`).
async fn write_macro_indicators(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    outputs: &CycleOutputs,
) -> Result<(), DomainError> {
    let rows: Vec<&MacroIndicatorRow> = outputs
        .macro_indicators
        .iter()
        .filter(|r| macro_row_fits(r))
        .collect();
    let skipped = outputs.macro_indicators.len() - rows.len();
    if skipped > 0 {
        tracing::warn!(
            skipped,
            "baris indikator makro melebihi batas kolom; tidak disimpan"
        );
    }
    if rows.is_empty() {
        return Ok(());
    }
    let col = |f: fn(&MacroIndicatorRow) -> String| rows.iter().map(|r| f(r)).collect::<Vec<String>>();
    let s = &outputs.summary;
    sqlx::query(
        r#"
        INSERT INTO ml_macro_indicators (
            cycle_id, cycle_timestamp, domain, indikator, wilayah_kode, periode, nilai, satuan,
            perubahan, sumber, is_carried_forward, last_available_date
        )
        SELECT $1, $2, m.domain, m.indikator, m.wilayah_kode, m.periode, m.nilai, m.satuan,
               m.perubahan, m.sumber, m.is_carried_forward, m.last_available_date
        FROM UNNEST($3::text[], $4::text[], $5::text[], $6::date[], $7::float8[], $8::text[], $9::float8[],
                    $10::text[], $11::bool[], $12::date[])
             WITH ORDINALITY AS m(domain, indikator, wilayah_kode, periode, nilai, satuan, perubahan, sumber,
                                  is_carried_forward, last_available_date, urutan)
        ORDER BY m.urutan
        "#,
    )
    .bind(&s.cycle_id)
    .bind(s.cycle_timestamp)
    .bind(col(|r| r.domain.clone()))
    .bind(col(|r| r.indikator.clone()))
    .bind(col(|r| r.wilayah_kode.clone()))
    .bind(rows.iter().map(|r| r.periode).collect::<Vec<NaiveDate>>())
    .bind(rows.iter().map(|r| r.nilai).collect::<Vec<f64>>())
    .bind(col(|r| r.satuan.clone()))
    .bind(
        rows.iter()
            .map(|r| r.perubahan.filter(|v| v.is_finite()))
            .collect::<Vec<Option<f64>>>(),
    )
    .bind(col(|r| r.sumber.clone()))
    .bind(rows.iter().map(|r| r.is_carried_forward).collect::<Vec<bool>>())
    .bind(
        rows.iter()
            .map(|r| r.last_available_date)
            .collect::<Vec<Option<NaiveDate>>>(),
    )
    .execute(&mut **tx)
    .await
    .map_err(|e| DomainError::Storage(format!("gagal insert ml_macro_indicators: {e}")))?;
    Ok(())
}

/// Publish cycle promotion to Redis (`epoch` bump, cached summary, SSE pub/sub).
///
/// Failures degrade gracefully and never roll back the committed S3/PostgreSQL cycle.
pub async fn notify_redis(redis_url: &str, outputs: &CycleOutputs) -> Option<u64> {
    if redis_url.trim().is_empty() {
        return None;
    }
    let client = match redis::Client::open(redis_url) {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "Redis client gagal dibuka; lewati cache epoch/SSE");
            return None;
        }
    };
    let mut conn = match client.get_multiplexed_async_connection().await {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(error = %e, "Redis tidak terjangkau; graceful degradation aktif");
            return None;
        }
    };

    let epoch: u64 = conn.incr(REDIS_EPOCH_KEY, 1_u64).await.unwrap_or(0);
    let summary_json = serde_json::to_string(&outputs.summary).unwrap_or_default();
    let _: Result<(), _> = conn
        .set_ex(REDIS_LATEST_CYCLE_KEY, &summary_json, REDIS_LATEST_TTL_SECS)
        .await;
    let event = serde_json::json!({
        "event": "cycle_promoted",
        "cycle_id": outputs.summary.cycle_id,
        "epoch": epoch,
    })
    .to_string();
    let _: Result<usize, _> = conn.publish(REDIS_EVENTS_CHANNEL, event).await;
    Some(epoch)
}

/// Prune PostgreSQL hot-window rows older than `retention_days` (default 90; cold archive remains in S3).
pub async fn prune_hot_window(pool: &PgPool, retention_days: Option<u32>) -> Result<u64, DomainError> {
    let days = retention_days.unwrap_or(HOT_WINDOW_DAYS) as i64;
    let cutoff = Utc::now() - TimeDelta::days(days);
    let res = sqlx::query("DELETE FROM ml_training_cycles WHERE cycle_timestamp < $1")
        .bind(cutoff)
        .execute(pool)
        .await
        .map_err(|e| DomainError::Storage(format!("gagal pruning hot window: {e}")))?;
    Ok(res.rows_affected())
}

/// Execute the complete atomic 3-step serving commit (S3 archive -> PG tx -> Redis epoch/SSE).
pub async fn commit_cycle_3step(
    store: &dyn AsyncObjectStore,
    pool: &PgPool,
    redis_url: &str,
    outputs: &CycleOutputs,
    model_version: &str,
) -> Result<CommitReceipt, DomainError> {
    let (s3_serving_prefix, manifest_key, manifest_sha256) =
        archive_to_s3(store, outputs, model_version).await?;
    commit_to_postgres(pool, outputs, model_version, &s3_serving_prefix, &manifest_key).await?;
    let redis_epoch = notify_redis(redis_url, outputs).await;

    Ok(CommitReceipt {
        cycle_id: outputs.summary.cycle_id.clone(),
        s3_serving_prefix,
        manifest_key,
        manifest_sha256,
        postgres_committed: true,
        redis_epoch,
    })
}

/// Helper to compute cutoff date in `NaiveDate` (used by callers constructing `CycleOutputs`).
pub fn hot_window_cutoff_date(today: NaiveDate, retention_days: u32) -> NaiveDate {
    today - TimeDelta::days(retention_days as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_store::InMemoryObjectStore;
    use ml_domain::entities::CycleSummary;

    #[tokio::test]
    async fn archive_to_s3_writes_immutable_output_and_updates_manifest_with_cas() {
        let store = InMemoryObjectStore::default();
        let day = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let outputs = CycleOutputs {
            summary: CycleSummary {
                cycle_id: "C20260630T10Z".into(),
                cycle_timestamp: Utc::now(),
                data_cutoff: day,
                duration_ms: Some(1200),
                status: CycleStatus::Succeeded,
                message: "ok".into(),
                code_version: ml_domain::VERSION.into(),
                target_inflasi: Some("INDEKS_PANGAN".into()),
                counts: BTreeMap::new(),
                model_metrics: serde_json::json!({}),
            },
            forecasts: vec![],
            clusters: vec![],
            risk_predictions: vec![],
            xai: vec![],
            ews_signals: vec![],
            macro_indicators: vec![],
        };

        let (prefix, manifest_key, sha1) = archive_to_s3(&store, &outputs, "v1").await.unwrap();
        assert!(prefix.starts_with("gold/serving/"));
        assert_eq!(manifest_key, "models/manifests/active.json");

        // Second cycle must chain `previous_version = Some("v1")` via ETag CAS.
        let (_, _, sha2) = archive_to_s3(&store, &outputs, "v2").await.unwrap();
        assert_ne!(sha1, sha2);

        let obj = store.get_bytes(&manifest_key).await.unwrap();
        let active: ActiveManifest = serde_json::from_slice(&obj.bytes).unwrap();
        assert_eq!(active.version, "v2");
        assert_eq!(active.previous_version.as_deref(), Some("v1"));
    }
}
