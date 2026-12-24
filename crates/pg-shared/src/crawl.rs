//! PostgreSQL metadata & field-sync repository helpers for `crawler`:
//! - `public.crawl_runs` idempotent upsert, freshness & failed-source queries
//! - `ml.v_raw_harga` read-only field price reader (respects `pg-app`/`pg-ml` isolation)
//! - Transaction-scoped advisory lock helper using canonical `garda.job.<name>` keys

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use kernel::{KernelError, canonical_job_lock_string};
use serde::Serialize;
use sqlx::{PgExecutor, PgPool, Postgres, Row, Transaction};

/// Strongly-typed metadata row matching `public.crawl_runs` CHECK constraints.
#[derive(Debug, Clone)]
pub struct CrawlRunUpsert {
    pub run_id: String,
    pub crawler: String,
    pub source_code: String,
    pub dataset_name: String,
    pub crawl_date: NaiveDate,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: String,
    pub new_count: i32,
    pub carried_forward_count: i32,
    /// Rows left out because they are already stored unchanged.
    pub duplicate_count: i32,
    pub last_available_date: Option<NaiveDate>,
    pub s3_prefix: String,
    pub schema_version: String,
    /// SHA-256 of the stored Parquet object (lets readers prove the object is the one this run wrote).
    pub payload_sha256: String,
    /// SHA-256 of the upstream responses, used to detect unchanged data on the next crawl.
    pub source_sha256: String,
    pub message: String,
    pub trigger: String,
    pub details: CrawlDetails,
}

/// Row counts of `crawl_runs.rincian`, read by the data quality page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CrawlDetails {
    /// Rows stored in the application tables.
    pub silver: u64,
    /// Rows whose commodity is not in the master, per source code.
    #[serde(rename = "tak_terpetakan")]
    pub unmapped: BTreeMap<String, u64>,
    /// Rows the source sent that could not be used, per reason.
    #[serde(rename = "tidak_valid")]
    pub rejected: BTreeMap<String, u64>,
    /// Row counts of the comparison with `crawl_data_keys` (new, revised, …).
    #[serde(rename = "dedup", skip_serializing_if = "BTreeMap::is_empty")]
    pub dedup: BTreeMap<String, u64>,
    /// `BLOCKED_CAPTCHA` when the source asked for a CAPTCHA and the crawler stopped.
    #[serde(rename = "kode_blokir", skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
}

/// Sanitized field entry row read from PostgreSQL view `ml.v_raw_harga`.
#[derive(Debug, Clone)]
pub struct RawHargaViewRow {
    pub id: i64,
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub pasar_id: String,
    pub tipe: String,
    pub harga: i32,
    pub status: String,
    pub dicatat_pada: DateTime<Utc>,
    pub tanggal: NaiveDate,
}

/// Try acquiring a canonical transaction-scoped advisory lock (`garda.job.crawler.<scope>`).
pub async fn try_lock_crawler_job(
    tx: &mut Transaction<'_, Postgres>,
    scope: &str,
) -> Result<bool, KernelError> {
    let canonical = canonical_job_lock_string(&format!("crawler.{scope}"));
    sqlx::query_scalar::<_, bool>("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(canonical)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| KernelError::Internal(format!("advisory lock crawler gagal: {e}")))
}

/// Idempotently upsert one run metadata row into `public.crawl_runs`.
pub async fn upsert_crawl_run<'e>(db: impl PgExecutor<'e>, row: &CrawlRunUpsert) -> Result<(), KernelError> {
    let details = serde_json::to_value(&row.details)
        .map_err(|e| KernelError::Internal(format!("rincian crawl_runs gagal: {e}")))?;
    let padded_sha = format!("{:<64}", &row.payload_sha256[..row.payload_sha256.len().min(64)]);
    sqlx::query(
        r#"
        INSERT INTO public.crawl_runs (
            run_id, crawler, sumber, dataset, crawl_date, mulai, selesai, status,
            jumlah_baru, jumlah_diteruskan, last_available_date, s3_prefix,
            schema_version, payload_sha256, pesan, pemicu, sumber_sha256, rincian,
            jumlah_dilewati_duplikat
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19)
        ON CONFLICT (run_id) DO UPDATE SET
            crawler = EXCLUDED.crawler,
            selesai = EXCLUDED.selesai,
            status = EXCLUDED.status,
            jumlah_baru = EXCLUDED.jumlah_baru,
            jumlah_diteruskan = EXCLUDED.jumlah_diteruskan,
            last_available_date = EXCLUDED.last_available_date,
            s3_prefix = EXCLUDED.s3_prefix,
            payload_sha256 = EXCLUDED.payload_sha256,
            sumber_sha256 = EXCLUDED.sumber_sha256,
            pesan = EXCLUDED.pesan,
            rincian = EXCLUDED.rincian,
            jumlah_dilewati_duplikat = EXCLUDED.jumlah_dilewati_duplikat
        "#,
    )
    .bind(&row.run_id)
    .bind(&row.crawler)
    .bind(row.source_code.trim().to_ascii_uppercase())
    .bind(row.dataset_name.trim().to_ascii_lowercase())
    .bind(row.crawl_date)
    .bind(row.started_at)
    .bind(row.finished_at)
    .bind(&row.status)
    .bind(row.new_count.max(0))
    .bind(row.carried_forward_count.max(0))
    .bind(row.last_available_date)
    .bind(&row.s3_prefix)
    .bind(&row.schema_version)
    .bind(padded_sha)
    .bind(&row.message)
    .bind(&row.trigger)
    .bind(&row.source_sha256)
    .bind(details)
    .bind(row.duplicate_count.max(0))
    .execute(db)
    .await
    .map_err(|e| KernelError::Internal(format!("upsert public.crawl_runs gagal: {e}")))?;
    Ok(())
}

/// Find latest retryable ERROR sources in `public.crawl_runs` (excluding `DILEWATI: ` guards).
pub async fn find_failed_sources(
    pool: &PgPool,
    ordered_sources: &[&str],
) -> Result<Vec<String>, KernelError> {
    let rows = sqlx::query(
        r#"
        SELECT DISTINCT ON (sumber, dataset) sumber, status, pesan
        FROM public.crawl_runs
        ORDER BY sumber, dataset, selesai DESC NULLS LAST, created_at DESC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("baca failed sources dari crawl_runs gagal: {e}")))?;

    let mut failed_set = std::collections::BTreeSet::new();
    for row in rows {
        let sumber: String = row.try_get("sumber").map_err(|e| KernelError::Internal(e.to_string()))?;
        let status: String = row.try_get("status").map_err(|e| KernelError::Internal(e.to_string()))?;
        let pesan: String = row.try_get("pesan").map_err(|e| KernelError::Internal(e.to_string()))?;
        if status == "ERROR" && !pesan.starts_with("DILEWATI: ") {
            failed_set.insert(sumber.to_ascii_uppercase());
        }
    }

    Ok(ordered_sources
        .iter()
        .filter(|src| failed_set.contains(**src))
        .map(|src| (*src).to_string())
        .collect())
}

/// Crawler sources whose catalogue entry is paused; they are neither scheduled nor part of a run of every source.
pub async fn paused_sources(pool: &PgPool) -> Result<Vec<String>, KernelError> {
    sqlx::query_scalar("SELECT DISTINCT unnest(sumber_crawl) FROM sumber_data WHERE status = 'DIJEDA'")
        .fetch_all(pool)
        .await
        .map_err(|e| KernelError::Internal(format!("baca sumber dijeda gagal: {e}")))
}

/// Read the latest non-error WIB crawl date for `source_code` (restores daily scheduler slot).
pub async fn latest_successful_crawl_date(
    pool: &PgPool,
    source_code: &str,
) -> Result<Option<NaiveDate>, KernelError> {
    sqlx::query_scalar(
        r#"
        SELECT max(crawl_date)
        FROM public.crawl_runs
        WHERE sumber = $1
          AND status IN ('FRESH', 'STALE_CARRIED_FORWARD', 'SKIPPED_DUPLICATE')
        "#,
    )
    .bind(source_code.trim().to_ascii_uppercase())
    .fetch_one(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("baca slot harian crawl_runs gagal: {e}")))
}

/// Check whether identical upstream data for `(sumber, dataset)` is already stored.
///
/// Only runs that stored rows count. An empty response must never mark later runs as duplicates.
/// `storage_root` (`s3://<bucket>/` or a local folder) limits the check to the storage in use: after a
/// bucket change the same data has to be stored again.
pub async fn has_duplicate_source_sha(
    pool: &PgPool,
    source_code: &str,
    dataset_name: &str,
    source_sha256: &str,
    storage_root: &str,
) -> Result<bool, KernelError> {
    sqlx::query_scalar(
        r#"
        SELECT EXISTS (
            SELECT 1 FROM public.crawl_runs
            WHERE sumber = $1 AND dataset = $2 AND sumber_sha256 = $3
              AND status = 'FRESH' AND jumlah_baru > 0
              AND starts_with(s3_prefix, $4)
        )
        "#,
    )
    .bind(source_code.trim().to_ascii_uppercase())
    .bind(dataset_name.trim().to_ascii_lowercase())
    .bind(source_sha256)
    .bind(storage_root)
    .fetch_one(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("cek duplikat crawl_runs gagal: {e}")))
}

/// `source_sha256` of the newest stored run of a dataset; `None` without one under `storage_root`.
pub async fn newest_stored_source_sha(
    pool: &PgPool,
    source_code: &str,
    dataset_name: &str,
    storage_root: &str,
) -> Result<Option<String>, KernelError> {
    sqlx::query_scalar(
        "SELECT trim(sumber_sha256) FROM public.crawl_runs
          WHERE sumber = $1 AND dataset = $2 AND status = 'FRESH' AND jumlah_baru > 0 AND starts_with(s3_prefix, $3)
          ORDER BY selesai DESC NULLS LAST, created_at DESC LIMIT 1",
    )
    .bind(source_code)
    .bind(dataset_name)
    .bind(storage_root)
    .fetch_optional(pool)
    .await
    .map(Option::flatten)
    .map_err(|e| KernelError::Internal(format!("baca hash run terbaru gagal: {e}")))
}

/// Read validated/published field entries strictly through PostgreSQL view `ml.v_raw_harga`.
pub async fn read_raw_harga_view(pool: &PgPool) -> Result<Vec<RawHargaViewRow>, KernelError> {
    let rows = sqlx::query(
        r#"
        SELECT id, komoditas_kode, kabupaten_kode, pasar_id, tipe, harga, status, dicatat_pada, tanggal
        FROM ml.v_raw_harga
        ORDER BY dicatat_pada ASC, id ASC
        "#,
    )
    .fetch_all(pool)
    .await
    .map_err(|e| KernelError::Internal(format!("baca view ml.v_raw_harga gagal: {e}")))?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(RawHargaViewRow {
            id: row.try_get("id").map_err(|e| KernelError::Internal(e.to_string()))?,
            komoditas_kode: row.try_get("komoditas_kode").map_err(|e| KernelError::Internal(e.to_string()))?,
            kabupaten_kode: row.try_get("kabupaten_kode").map_err(|e| KernelError::Internal(e.to_string()))?,
            pasar_id: row.try_get("pasar_id").map_err(|e| KernelError::Internal(e.to_string()))?,
            tipe: row.try_get("tipe").map_err(|e| KernelError::Internal(e.to_string()))?,
            harga: row.try_get("harga").map_err(|e| KernelError::Internal(e.to_string()))?,
            status: row.try_get("status").map_err(|e| KernelError::Internal(e.to_string()))?,
            dicatat_pada: row.try_get("dicatat_pada").map_err(|e| KernelError::Internal(e.to_string()))?,
            tanggal: row.try_get("tanggal").map_err(|e| KernelError::Internal(e.to_string()))?,
        });
    }
    Ok(out)
}
