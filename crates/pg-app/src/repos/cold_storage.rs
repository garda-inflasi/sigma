//! Cold storage repository helpers (#13) without `Option<secondary>` fallback chains.

use kernel::KernelError;
use sqlx::PgPool;
use uuid::Uuid;

/// Resolve a cold-storage facility UUID from either UUID string or facility `kode`.
pub async fn resolve_cold_storage_id(
    pool: &PgPool,
    id_or_kode: &str,
) -> Result<Option<Uuid>, KernelError> {
    match Uuid::parse_str(id_or_kode) {
        Ok(uuid) => Ok(Some(uuid)),
        Err(_) => sqlx::query_scalar("SELECT id FROM public.cold_storage WHERE kode = $1 LIMIT 1")
            .bind(id_or_kode)
            .fetch_optional(pool)
            .await
            .map_err(|e| KernelError::Internal(format!("resolve_cold_storage_id gagal: {e}"))),
    }
}
