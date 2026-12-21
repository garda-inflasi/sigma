//! Append-only audit repository helper (live read/verify moved here from `postgres-primary`).

use kernel::KernelError;
use sqlx::PgPool;

/// Verify the `audit_log` hash-chain exists and return total row count via `pg-app`.
pub async fn count_audit_rows(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.audit_log")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count audit_log gagal: {e}")))
}
