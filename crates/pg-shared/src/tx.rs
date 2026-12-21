//! Transaction helpers: `REPEATABLE READ READ ONLY`, canonical Go<->Rust advisory locks,
//! and atomic transactional `audit_log` writer.

use kernel::{KernelError, LockKey, canonical_job_lock_string};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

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

#[derive(Debug, Clone)]
pub struct AuditTxInput {
    pub pengguna_id: Option<Uuid>,
    pub aksi: String,
    pub entitas: String,
    pub entitas_id: Option<String>,
    pub hasil: String,
    pub metadata: Value,
}

/// Write one row into `audit_log` inside an existing DB transaction so business writes and audit
/// commit or roll back atomically together.
pub async fn record_audit_tx(
    tx: &mut Transaction<'_, Postgres>,
    event: &AuditTxInput,
) -> Result<(), KernelError> {
    sqlx::query(
        "INSERT INTO audit_log (pengguna_id, aksi, entitas, entitas_id, hasil, metadata)
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(event.pengguna_id)
    .bind(&event.aksi)
    .bind(&event.entitas)
    .bind(&event.entitas_id)
    .bind(&event.hasil)
    .bind(&event.metadata)
    .execute(&mut **tx)
    .await
    .map_err(|e| KernelError::Internal(format!("tulis audit_log gagal: {e}")))?;
    Ok(())
}
