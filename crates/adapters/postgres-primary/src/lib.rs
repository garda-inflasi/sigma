//! PostgreSQL primary adapter (SQLx): pool builder, readiness probe, advisory lock,
//! `REPEATABLE READ READ ONLY` helper, and live G1 repositories (`eksekutif`, `kpi`,
//! `siklus`, `master`). ZERO MongoDB or `pgvector`.

/// `ORDER BY` terms that pick the one official source of a price pair: PIHPS while its newest price is at most three
/// days older than the reference day, then SP2KP, then the rest. The sources sit at different levels, so a change is
/// only ever measured within one of them, and every page has to pick the same one.
macro_rules! urut_sumber {
    ($kode:literal, $tanggal:literal, $acuan:literal) => {
        concat!(
            "(", $tanggal, " < ", $acuan, " - 3), CASE ", $kode,
            " WHEN 'SRC-BI' THEN 1 WHEN 'SRC-SP2KP' THEN 2 ELSE 3 END, ", $kode
        )
    };
}

pub mod audit_ops;
pub mod audit_tx;
pub mod brief_ops;
pub mod cold_storage_ops;
pub mod crawler_dataset_ops;
pub mod auth_ops;
pub mod dashboard_ops;
pub mod domain;
pub mod ews_ops;
pub mod g1;
pub mod harga_ops;
pub mod hnt_ops;
pub mod iam_master_ops;
pub mod impor_data_ops;
pub mod indikator_ops;
pub mod inflasi_ops;
pub mod intervensi_ops;
pub mod kalender_ops;
pub mod kpi_ops;
pub mod lapangan_ops;
pub mod master_ops;
pub mod ops_05_10;
pub mod ops_11_16;
pub mod ops_17_21;
pub mod ops_ingestion_medallion;
pub mod ops_secondary;
pub mod ml_evaluasi_ops;
pub mod ml_terbit_ops;
pub mod pemerataan_ops;
pub mod perkiraan_ops;
pub mod prediksi_ops;
mod rujukan;
pub mod riwayat_ops;
pub mod rute_ops;
mod siklus_engine;
pub mod impersonasi_ops;
pub mod sesi_ops;
pub mod sumber_ops;
pub mod worker_ops;

use std::time::Duration;

use kernel::KernelError;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

pub use audit_ops::{AuditIntegrityReport, AuditListQuery, verify_audit_chain_live};
pub use brief_ops::DrafBrief;
pub use cold_storage_ops::{AksiLot, Pembacaan, PermintaanTransaksi, SaringStok, UbahFasilitas};
pub use crawler_dataset_ops::{GrupDataset, PgCrawlerDatasetOps, RunDataset, SaringRunDataset};
pub use audit_tx::{AuditWriteEvent, attach_impersonation_metadata, record_audit_tx};
pub use auth_ops::{PgAuthOps, sisa_detik};
pub use dashboard_ops::Wilayah;
pub use domain::{EKSPOR_PENGGUNA_MAKS_BARIS, PgDomainRepo, UserListQuery};
pub use hnt_ops::{FiskalBaris, HarianBaris, InflasiBaris, PgHntOps, ProyeksiBaris, RataBaris, SaringHnt};
pub use iam_master_ops::{PgAdminMasterOps, UndanganImpor, check_audit_log_privileges, verify_catalog_against_db};
pub use impor_data_ops::{AKSI_IMPOR, HasilImpor, PermintaanImpor, PgImporDataOps, RingkasanImpor};
pub use inflasi_ops::{KonteksInflasi, PgInflasiOps, PrediksiBaris, RiwayatPrediksi};
pub use indikator_ops::{FaktaRunDataset, IndikatorBaris, ObservasiBaris, PgIndikatorOps, RunRingkas};
pub use ews_ops::{
    AturanUpdate, EwsFilter, HasilAksiEws, HasilAturan, HasilEvaluasi, HasilKirim, MAKS_PERCOBAAN_NOTIFIKASI, PesanEws,
};
pub use harga_ops::{CreateHargaInput, HargaFilter, HasilBulkHarga, HasilKirimHarga, MAKS_LIMIT_HARGA};
pub use kalender_ops::{
    AKSI_IMPOR_KALENDER, FaseBaru, FaseUbah, ImporKalender, PgKalenderOps, Pelaku as PelakuKalender, Perpanjangan,
    SaringKalender, hari_ini_wib,
};
pub use intervensi_ops::{AksiKartu, KartuBaru, Pelaku};
pub use master_ops::{LokasiFilter, PedagangFilter, PerubahanFilter, UsulanBaru};
pub use ops_05_10::{PgOps0510, redact_config_json};
pub use ops_11_16::{GangguanInput, PgOps1116};
pub use ops_17_21::PgOps1721;
pub use ops_ingestion_medallion::PgMedallionOps;
pub use ops_secondary::{CakupanPeran, PgSecondaryOps};
pub use ml_evaluasi_ops::PgMlEvaluasiOps;
pub use ml_terbit_ops::PgMlTerbitOps;
pub use prediksi_ops::PgPrediksiOps;
pub use rujukan::Rujukan;
pub use rute_ops::{GangguanUbah, NeracaKomoditas, RencanaBaru, RuteRencana, SUMBER_PERKIRAAN, SaldoWilayah};
pub use sumber_ops::{AksiSumber, RekapCrawl, SumberJalan};
pub use worker_ops::{
    AUDIT_MAINTENANCE_LOCK_KEY, MigrationEntry, MigrationReport, OutboxRelayReport, PgWorkerOps,
    derive_lock_key, enqueue_outbox_tx, extract_goose_up_sql, outbox_retry_backoff_secs,
    run_goose_migrations,
};
pub use g1::{
    AturanSiklusRow, DaerahEksekutif, DampakAgregat, EksekutifResponse, FiskalBlock, InflasiBlock, InstrumenItem,
    PemerataanRingkas, PenurunanKab, PrioritasEksekutif,
    IntervensiHitung, KabupatenRow, KomoditasRow, KpiIndikatorRow, KpiNilaiRow,
    KpiTargetRow, NeracaBlock, NeracaItem, PasarRow,
    PenyumbangItem, PgG1Repo, SasaranBlock, SiklusAktifResponse, TitikSeriItem,
};

#[derive(Debug, Clone)]
pub struct PgConfig {
    pub url: String,
    pub max_connections: u32,
    pub acquire_timeout_secs: u64,
}

impl PgConfig {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            max_connections: 10,
            acquire_timeout_secs: 5,
        }
    }
}

pub async fn connect_pool(cfg: &PgConfig) -> Result<PgPool, KernelError> {
    PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .acquire_timeout(Duration::from_secs(cfg.acquire_timeout_secs))
        .connect(&cfg.url)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "gagal koneksi PostgreSQL");
            KernelError::Internal("gagal koneksi basis data".into())
        })
}

pub async fn healthcheck(pool: &PgPool) -> Result<Option<i64>, KernelError> {
    let one: i32 = sqlx::query_scalar("SELECT 1")
        .fetch_one(pool)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "ping PostgreSQL gagal");
            KernelError::Internal("gagal koneksi basis data".into())
        })?;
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

/// Start a snapshot-consistent `REPEATABLE READ READ ONLY` transaction (required for `stok`/`logistik`).
pub async fn begin_repeatable_read_ro(
    pool: &PgPool,
) -> Result<Transaction<'_, Postgres>, KernelError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "begin tx gagal");
            KernelError::Internal("kesalahan transaksi basis data".into())
        })?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "set REPEATABLE READ gagal");
            KernelError::Internal("kesalahan transaksi basis data".into())
        })?;
    Ok(tx)
}

/// Non-blocking PostgreSQL advisory lock (`pg_try_advisory_xact_lock`).
pub async fn try_advisory_xact_lock(
    tx: &mut Transaction<'_, Postgres>,
    key: i64,
) -> Result<bool, KernelError> {
    sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock($1)")
        .bind(key)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| {
            tracing::error!(error = %e, "advisory lock gagal");
            KernelError::Internal("kesalahan kunci transaksi basis data".into())
        })
}
