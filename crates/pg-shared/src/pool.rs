//! Typed PostgreSQL pool builder and readiness probe.

use std::time::Duration;

use kernel::{KernelError, validate_pool_budget};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

#[derive(Debug, Clone)]
pub struct PgPoolConfig {
    pub service_name: String,
    pub url: String,
    pub max_connections: u32,
    pub pg_max_connections: u32,
    pub acquire_timeout_secs: u64,
}

impl PgPoolConfig {
    pub fn new(service_name: impl Into<String>, url: impl Into<String>, max_connections: u32) -> Self {
        Self {
            service_name: service_name.into(),
            url: url.into(),
            max_connections,
            pg_max_connections: 100,
            acquire_timeout_secs: 5,
        }
    }
}

pub async fn build_pool(cfg: &PgPoolConfig) -> Result<PgPool, KernelError> {
    validate_pool_budget(&cfg.service_name, cfg.max_connections, cfg.pg_max_connections)
        .map_err(KernelError::Validation)?;
    PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .acquire_timeout(Duration::from_secs(cfg.acquire_timeout_secs))
        .connect(&cfg.url)
        .await
        .map_err(|e| KernelError::Internal(format!("gagal koneksi PostgreSQL ({}): {e}", cfg.service_name)))
}

pub async fn healthcheck(pool: &PgPool) -> Result<Option<i64>, KernelError> {
    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("ping PostgreSQL gagal: {e}")))?;
    debug_assert_eq!(one, 1);
    let version: Option<i64> = sqlx::query_scalar(
        "SELECT max(version_id) FROM goose_db_version WHERE is_applied = true",
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();
    Ok(version)
}
