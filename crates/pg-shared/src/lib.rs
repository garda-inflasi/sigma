//! Shared PostgreSQL infrastructure: pool builder, transactions, atomic audit helper,
//! canonical advisory locks (`LockKey` / `hashtextextended`), and single migration source.

pub mod crawl;
pub mod migrate;
pub mod pool;
pub mod tx;

pub use crawl::{
    CrawlRunUpsert, RawHargaViewRow, find_failed_sources, has_duplicate_payload_sha,
    latest_successful_crawl_date, read_raw_harga_view, try_lock_crawler_job, upsert_crawl_run,
};
pub use migrate::{MIGRATIONS_DIR, MigrationSummary, list_migration_versions};
pub use pool::{PgPoolConfig, build_pool, healthcheck};
pub use tx::{
    AuditTxInput, begin_repeatable_read_ro, record_audit_tx, resolve_canonical_lock_key,
    try_lock_xact,
};
