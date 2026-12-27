//! Shared PostgreSQL infrastructure: pool builder, transactions, atomic audit helper,
//! canonical advisory locks (`LockKey` / `hashtextextended`), and single migration source.

pub mod audit_tx;
pub mod crawl;
pub mod crawl_keys;
pub mod crawl_locks;
pub mod makro;
pub mod migrate;
pub mod outbox;
pub mod pool;
pub mod sesi;
pub mod silver;
pub mod tx;

pub use crawl::{
    CrawlDetails, CrawlRunUpsert, RawHargaViewRow, find_failed_sources, has_duplicate_source_sha, latest_successful_crawl_date, newest_stored_source_sha, paused_sources, read_raw_harga_view, try_lock_crawler_job, upsert_crawl_run,
};
pub use crawl_keys::{
    DatasetScope, commit_run_with_keys, finish_backfill_chunk, finished_backfill_chunks, load_data_keys,
    scheduled_pieces,
};
pub use crawl_locks::HostLocks;
pub use makro::{IndikatorMakroRow, KATEGORI_INDIKATOR, KatalogIndikatorRow, upsert_indikator_makro};
pub use migrate::{MIGRATIONS_DIR, MigrationSummary, list_migration_versions};
pub use pool::{PgPoolConfig, build_pool, healthcheck};
pub use silver::{
    CuacaHarianRow, HargaEksternalRow, HargaRataRow, InflasiBulananRow, upsert_cuaca_harian, upsert_harga_eksternal,
    upsert_harga_rata_wilayah, upsert_inflasi_bulanan, inflation_release_stored, newest_bps_periods, published_inflation, stored_headline_figures,
};
pub use tx::{
    begin_repeatable_read_ro, resolve_canonical_lock_key,
    try_lock_xact,
};
