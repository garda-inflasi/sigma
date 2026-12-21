//! Ingestion repository helpers (#05) for `sumber_data`, `eksekusi_sumber` (anti-double-run),
//! and bronze/silver operational metadata.

use kernel::KernelError;
use sqlx::PgPool;
use uuid::Uuid;

/// Check whether a `sumber_data` source currently has a `BERJALAN` execution row
/// (matches partial unique index `uq_eksekusi_sumber_berjalan`).
pub async fn has_active_eksekusi(pool: &PgPool, sumber_id: Uuid) -> Result<bool, KernelError> {
    let exists: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM public.eksekusi_sumber
          WHERE sumber_id = $1 AND status = 'BERJALAN'
          LIMIT 1",
    )
    .bind(sumber_id)
    .fetch_optional(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("query has_active_eksekusi gagal: {e}")))?;
    Ok(exists.is_some())
}

/// Count bronze rows (`data_mentah`) ingested for observability & freshness checks.
pub async fn count_data_mentah(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.data_mentah")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count data_mentah gagal: {e}")))
}
