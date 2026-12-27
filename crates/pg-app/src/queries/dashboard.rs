//! Operational dashboard read queries (#08) using `REPEATABLE READ READ ONLY`.

use kernel::KernelError;
use sqlx::PgPool;

/// Count published price entries inside a consistent `REPEATABLE READ READ ONLY` snapshot.
pub async fn count_published_harga_snapshot(pool: &PgPool) -> Result<i64, KernelError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| KernelError::Internal(format!("begin snapshot dashboard gagal: {e}")))?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| KernelError::Internal(format!("set snapshot isolation gagal: {e}")))?;
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM public.entri_harga WHERE status = 'DIPUBLIKASI'")
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| KernelError::Internal(format!("count published harga gagal: {e}")))?;
    tx.commit()
        .await
        .map_err(|e| KernelError::Internal(format!("commit snapshot dashboard gagal: {e}")))?;
    Ok(count)
}
