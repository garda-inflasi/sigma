//! Data layer & Medallion pipeline crate for `mlv2` (milestone M1).
//!
//! Stack: **PostgreSQL + Redis/Valkey + S3/MinIO** — zero MongoDB, zero `pgvector`.
//!
//! Four strictly separated zones:
//! 1. Raw (`raw/` Parquet zstd + PG `crawl_runs` + PG field entries) — immutable.
//! 2. Delta & Silver/Gold (`silver/`, `gold/delta/`, `gold/snapshots/`).
//! 3. Trained & Memory (`models/`, `trained_ledger.parquet`, `memory/`).
//! 4. Serving (`gold/serving/` cold archive + PG hot window + Redis `epoch`/SSE).

pub mod artifact_store;
pub mod calendar;
pub mod indikator_makro;
pub mod ledger;
pub mod lock_manager;
pub mod medallion;
pub mod raw_discovery;
pub mod raw_reader;
pub mod region_context;
pub mod registry_sync;
pub mod schemas;
pub mod serving_writer;
pub mod time_utils;

pub use ml_domain;
