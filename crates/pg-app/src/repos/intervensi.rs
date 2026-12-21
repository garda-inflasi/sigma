//! Intervention & Policy Brief repository helpers (`pg-app/src/repos/intervensi.rs`).

use kernel::KernelError;
use sqlx::PgPool;

/// Lookup existing intervention card linked to an EWS alert ID (anti-duplicate guard).
pub async fn find_card_by_ews_alert(pool: &PgPool, alert_id: i64) -> Result<Option<String>, KernelError> {
    sqlx::query_scalar("SELECT id::text FROM public.intervensi WHERE ews_alert_id = $1 LIMIT 1")
        .bind(alert_id)
        .fetch_optional(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("lookup intervensi by ews_alert_id gagal: {e}")))
}
