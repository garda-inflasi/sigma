//! Spatial read queries (#12) — houses `gangguan_jalan` & `optimasi_rute` outside
//! `ops_ingestion_medallion.rs`.

use kernel::KernelError;
use sqlx::PgPool;

/// Count active road disruptions (`gangguan_jalan`) for spatial overlay & Valhalla exclusions.
pub async fn count_active_gangguan_jalan(pool: &PgPool) -> Result<i64, KernelError> {
    sqlx::query_scalar("SELECT COUNT(*) FROM public.gangguan_jalan WHERE aktif = true")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("count gangguan_jalan gagal: {e}")))
}
