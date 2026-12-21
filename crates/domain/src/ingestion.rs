//! Ingestion bounded context (#05) — pure domain rules, ports (without duplicate `Fetcher`),
//! and concrete `IngestionService`. Zero `axum`, zero `sqlx`, zero `redis`.

pub mod domain;
pub mod ports;
pub mod service;

pub use domain::{
    EksekusiStatus, RawPayloadItem, SumberData, SumberDataStatus, build_idempotency_key,
    deduplicate_by_key, ensure_no_active_run, validate_ingestion_batch,
};
pub use ports::{ConnectorPort, IngestionRepository};
pub use service::{IngestionRunResult, IngestionService};
