//! Pure KPI SQL read queries (#16). CSV formatting stays strictly at the HTTP layer.

use kernel::KernelError;
use sqlx::PgPool;

/// Count KPI definitions registered in `kpi_definisi`.
pub async fn count_kpi_definitions(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.kpi_definisi")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count kpi_definisi gagal: {e}")))
}
