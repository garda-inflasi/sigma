//! Shared PostgreSQL infrastructure: pool builder, transactions, atomic audit helper,
//! canonical advisory locks (`LockKey` / `hashtextextended`), and single migration source.

pub mod crawl;
pub mod makro;
pub mod migrate;
pub mod pool;
pub mod silver;
pub mod tx;

pub use crawl::{
    CrawlDetails, CrawlRunUpsert, RawHargaViewRow, find_failed_sources, has_duplicate_source_sha, latest_successful_crawl_date, paused_sources, read_raw_harga_view, try_lock_crawler_job, upsert_crawl_run,
};
pub use makro::{IndikatorMakroRow, KATEGORI_INDIKATOR, KatalogIndikatorRow, upsert_indikator_makro};
pub use migrate::{MIGRATIONS_DIR, MigrationSummary, list_migration_versions};
pub use pool::{PgPoolConfig, build_pool, healthcheck};
pub use silver::{
    CuacaHarianRow, HargaEksternalRow, InflasiBulananRow, upsert_cuaca_harian, upsert_harga_eksternal,
    upsert_inflasi_bulanan,
};
pub use tx::{
    begin_repeatable_read_ro, resolve_canonical_lock_key,
    try_lock_xact,
};
