//! Unified `siklus` & ML integration repository (#17, #18) using `aturan_siklus`
//! (`ALERT_EWS` + `INFLASI_MTM`) and excluding synthetic shadow cycles.

use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

/// Fetch latest live (non-synthetic) ML cycle freshness snapshot.
pub async fn latest_live_ml_cycle(pool: &PgPool, max_age_secs: i64) -> Result<Value, KernelError> {
    let row = sqlx::query(
        "SELECT cycle_id, cycle_timestamp, status
           FROM public.ml_training_cycles
          WHERE NOT is_synthetic AND status IN ('BERHASIL', 'SEBAGIAN')
          ORDER BY cycle_timestamp DESC
          LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("query latest_live_ml_cycle gagal: {e}")))?;

    match row {
        Some(r) => {
            let ts: chrono::DateTime<chrono::Utc> = r.get("cycle_timestamp");
            let age_secs = (chrono::Utc::now() - ts).num_seconds();
            Ok(json!({
                "latest_cycle_id": r.get::<String, _>("cycle_id"),
                "latest_cycle_at": ts,
                "age_secs": age_secs,
                "is_stale": age_secs > max_age_secs,
                "degraded": false,
            }))
        }
        None => Ok(json!({
            "latest_cycle_id": Value::Null,
            "latest_cycle_at": Value::Null,
            "is_stale": true,
            "degraded": false,
        })),
    }
}

/// Parameters for inserting a `'KANDIDAT'` row into `public.model_registry`.
#[derive(Debug, Clone, Copy)]
pub struct ModelRegistryCandidateInsert<'a> {
    pub kode: &'a str,
    pub komoditas_kode: &'a str,
    pub nama: &'a str,
    pub versi: &'a str,
    pub mape: f64,
    pub drift: f64,
    pub algorithm: &'a str,
}

/// Persist a `'KANDIDAT'` row into `public.model_registry` (CQRS-lite write side for Task 13).
/// Call strictly AFTER `mlv2` (`POST /train`) succeeds outside any open DB transaction.
pub async fn insert_model_registry_candidate(
    pool: &PgPool,
    row: ModelRegistryCandidateInsert<'_>,
) -> Result<i64, KernelError> {
    let mape_safe = if row.mape.is_finite() && row.mape >= 0.0 {
        row.mape
    } else {
        return Err(KernelError::Validation("mape harus >= 0".into()));
    };
    let drift_safe = if row.drift.is_finite() { row.drift } else { 0.0 };
    sqlx::query_scalar::<_, i64>(
        "INSERT INTO public.model_registry
            (kode, komoditas_kode, nama, versi, mape, drift, status, sumber, algorithm, dilatih_pada)
         VALUES ($1, $2, $3, $4, $5, $6, 'KANDIDAT'::status_model, 'MODEL', $7, NOW())
         RETURNING id",
    )
    .bind(row.kode)
    .bind(row.komoditas_kode)
    .bind(row.nama)
    .bind(row.versi)
    .bind(mape_safe)
    .bind(drift_safe)
    .bind(row.algorithm)
    .fetch_one(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("insert model_registry KANDIDAT gagal: {e}")))
}
