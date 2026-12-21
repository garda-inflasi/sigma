//! Executive dashboard read queries (#09) — clean domain naming (free of `g1` wave naming).

use kernel::KernelError;
use sqlx::PgPool;

/// Count active EWS alerts for the executive summary strip.
pub async fn count_active_ews_alerts(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM public.ews_alert WHERE status IN ('BARU', 'DIPROSES')",
    )
    .fetch_one(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("count active ews_alert gagal: {e}")))
}
