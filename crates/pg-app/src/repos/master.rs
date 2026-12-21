//! Master data repository helpers (#04) separated out of `iam_master_ops.rs` without
//! `Option<secondary>` fallback chains.

use kernel::KernelError;
use sqlx::PgPool;

/// Fetch current entity version for optimistic `ETag`/`If-Match` concurrency checks.
pub async fn get_pasar_versi(pool: &PgPool, kode: &str) -> Result<Option<i32>, KernelError> {
    sqlx::query_scalar("SELECT versi FROM public.pasar WHERE kode = $1 LIMIT 1")
        .bind(kode)
        .fetch_optional(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("query get_pasar_versi gagal: {e}")))
}
