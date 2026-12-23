//! Pure crawler domain, catalogs (including all 70 BPS tables), validation gates,
//! carry-forward logic, and Zone 1 append-only ZSTD Parquet + manifest schema.
//!
//! Strictly framework- and I/O-free (0 `axum`, 0 `sqlx`, 0 `redis`, 0 `reqwest`).

pub mod config;
pub mod domain;
pub mod incremental;
pub mod schema;
pub mod validation;

/// Canonical schema version written to Parquet manifests and `public.crawl_runs`.
pub const SCHEMA_VERSION: &str = "v1";
/// Default crawler identifier recorded in `public.crawl_runs.crawler`.
pub const CRAWLER_NAME: &str = "garda-crawler";
