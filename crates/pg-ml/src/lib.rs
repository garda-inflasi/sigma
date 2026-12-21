//! PostgreSQL adapter dedicated strictly to `apps/mlv2` (medallion, feature store, DAG cycles).
//! STRICT ISOLATION: zero `axum`, zero `domain`, zero `pg-app`.

pub mod cycles;
pub mod feature_store;
pub mod medallion;
