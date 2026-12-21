//! Write repository for `harga` & `lapangan` (#06, #07 — Golden Slice)
//! with zero-N+1 batch queries (`WHERE entri_id = ANY($1)`) and fail-closed row scope.

use kernel::KernelError;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};

/// Fetch version snapshots for multiple price entries in a single batch query (eliminates N+1).
pub async fn fetch_versi_batch(pool: &PgPool, entri_ids: &[i64]) -> Result<Vec<Value>, KernelError> {
    if entri_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT entri_id, versi, harga, status::text AS status, oleh::text AS actor_id, waktu
           FROM entri_harga_versi
          WHERE entri_id = ANY($1)
          ORDER BY entri_id ASC, versi DESC",
    )
    .bind(entri_ids)
    .fetch_all(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("batch entri_harga_versi gagal: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "entri_id": r.get::<i64, _>("entri_id"),
                "versi": r.get::<i32, _>("versi"),
                "harga": r.get::<i32, _>("harga"),
                "status": r.get::<String, _>("status"),
                "actor_id": r.get::<Option<String>, _>("actor_id"),
                "waktu": r.get::<chrono::DateTime<chrono::Utc>, _>("waktu"),
            })
        })
        .collect())
}

/// Fetch history/lineage events for multiple price entries in a single batch query (eliminates N+1).
pub async fn fetch_riwayat_batch(pool: &PgPool, entri_ids: &[i64]) -> Result<Vec<Value>, KernelError> {
    if entri_ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(
        "SELECT entri_id, aksi, status_baru::text AS status, catatan, oleh::text AS actor_id, waktu
           FROM entri_harga_riwayat
          WHERE entri_id = ANY($1)
          ORDER BY entri_id ASC, waktu DESC",
    )
    .bind(entri_ids)
    .fetch_all(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("batch entri_harga_riwayat gagal: {e}")))?;

    Ok(rows
        .into_iter()
        .map(|r| {
            json!({
                "entri_id": r.get::<i64, _>("entri_id"),
                "aksi": r.get::<String, _>("aksi"),
                "status": r.get::<Option<String>, _>("status"),
                "catatan": r.get::<Option<String>, _>("catatan"),
                "actor_id": r.get::<Option<String>, _>("actor_id"),
                "waktu": r.get::<chrono::DateTime<chrono::Utc>, _>("waktu"),
            })
        })
        .collect())
}
