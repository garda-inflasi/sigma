//! EWS alert repository helper (`pg-app/src/repos/ews.rs`).

use kernel::KernelError;
use sqlx::PgPool;

/// Return count of active (non-`SELESAI`) EWS alerts matching Go parity default query.
pub async fn count_active_alerts(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.ews_alert WHERE status <> 'SELESAI'::status_ews")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count active ews_alert gagal: {e}")))
}
