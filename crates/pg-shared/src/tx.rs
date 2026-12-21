//! Transaction helpers: `REPEATABLE READ READ ONLY` and canonical Go<->Rust advisory locks.
//! Audit rows are hash-chained and written only by `postgres_primary::audit_tx`.

use kernel::{KernelError, LockKey, canonical_job_lock_string};
use sqlx::{PgPool, Postgres, Transaction};

/// Start a snapshot-consistent `REPEATABLE READ READ ONLY` transaction.
pub async fn begin_repeatable_read_ro(
    pool: &PgPool,
) -> Result<Transaction<'_, Postgres>, KernelError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| KernelError::Internal(format!("begin tx gagal: {e}")))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("set REPEATABLE READ gagal: {e}")))?;
    Ok(tx)
}

/// Non-blocking transaction-scoped advisory lock using `LockKey`.
pub async fn try_lock_xact(
    tx: &mut Transaction<'_, Postgres>,
    key: LockKey,
) -> Result<bool, KernelError> {
    sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
        .bind(key.as_i64())
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| KernelError::Internal(format!("advisory lock gagal: {e}")))
}

/// Resolve the canonical Go<->Rust job lock key via PostgreSQL `hashtextextended('garda.job.' || name, 0)`.
pub async fn resolve_canonical_lock_key(pool: &PgPool, job_name: &str) -> Result<i64, KernelError> {
    let canonical = canonical_job_lock_string(job_name);
    sqlx::query_scalar("SELECT hashtextextended($1, 0)")
        .bind(canonical)
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("hashtextextended gagal: {e}")))
}
