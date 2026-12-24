//! Pure ingestion bounded context: medallion entities, anti-SSRF URL guard, anti-double-run
//! checks, defensive parsers for `pihps` (SRC-BI), `bmkg` (SRC-BMKG), and `bps` (SRC-BPS), and the checks of the
//! official data import (`impor_resmi`), the release schedule and validity of crawled data (`jadwal_rilis`) and the
//! figures of the indicator catalogue and executive macro summary (`indikator_makro`).

pub mod impor_resmi;
pub mod indikator_makro;
pub mod inflasi_kota;
pub mod jadwal_rilis;
pub mod parsers;
pub mod ssrf;

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use parsers::{
    BmkgWeatherRecord, BpsInflationRecord, PihpsPriceRecord, parse_bmkg_forecast,
    parse_bps_datacontent, parse_pihps_grid,
};
pub use ssrf::validate_external_url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RunStatus {
    Berjalan,
    Berhasil,
    Gagal,
    Dibatalkan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SumberData {
    pub id: String,
    pub kode: String,
    pub nama: String,
    pub aktif: bool,
    pub terakhir_sukses: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EksekusiSumber {
    pub id: Uuid,
    pub sumber_id: String,
    pub status: RunStatus,
    pub mulai: DateTime<Utc>,
    pub selesai: Option<DateTime<Utc>>,
    pub baris_diproses: u64,
    pub baris_tak_terpetakan: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataMentah {
    pub id: Uuid,
    pub eksekusi_id: Uuid,
    pub s3_key: String,
    pub ukuran_byte: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PipelineStatus {
    pub bronze_count: u64,
    pub silver_count: u64,
    pub gold_refreshed_at: Option<DateTime<Utc>>,
}

/// Prevent concurrent runs for the same data source (matches unique partial index `status='BERJALAN'`).
pub fn ensure_no_active_run(has_running: bool, sumber_id: &str) -> Result<(), KernelError> {
    if has_running {
        return Err(KernelError::Conflict(format!(
            "eksekusi sumber '{sumber_id}' sedang BERJALAN"
        )));
    }
    Ok(())
}

pub trait Connector: Send + Sync {
    fn source_code(&self) -> &'static str;
}

pub trait Fetcher: Send + Sync {
    fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>, KernelError>;
}

pub trait SumberDataRepo: Send + Sync {
    fn list_sources(&self) -> Result<Vec<SumberData>, KernelError>;
    fn has_active_run(&self, sumber_id: &str) -> Result<bool, KernelError>;
}
