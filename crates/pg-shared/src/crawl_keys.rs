//! Row-level bookkeeping of `crawler`: which rows are already stored (`public.crawl_data_keys`) and which pieces of a
//! backfill are complete (`public.crawl_backfill_checkpoint`).

use std::collections::HashMap;

use chrono::NaiveDate;
use kernel::KernelError;
use sqlx::{PgPool, Postgres, Transaction};

use crate::crawl::{CrawlRunUpsert, upsert_crawl_run};

/// Rows per statement; a national budget chunk has tens of thousands.
const BATCH: usize = 5_000;

fn db(ctx: &str, e: sqlx::Error) -> KernelError {
    KernelError::Internal(format!("{ctx} gagal: {e}"))
}

/// Dataset whose rows are compared, and the bucket or folder they are stored in.
#[derive(Debug, Clone, Copy)]
pub struct DatasetScope<'a> {
    pub source_code: &'a str,
    pub dataset_name: &'a str,
    pub storage_root: &'a str,
}

/// Hash of every one of `keys` that is already stored under `scope.storage_root`.
pub async fn load_data_keys(
    tx: &mut Transaction<'_, Postgres>,
    scope: DatasetScope<'_>,
    keys: &[(String, NaiveDate)],
) -> Result<HashMap<(String, NaiveDate), String>, KernelError> {
    let mut out = HashMap::with_capacity(keys.len());
    for part in keys.chunks(BATCH) {
        let series: Vec<&str> = part.iter().map(|(k, _)| k.as_str()).collect();
        let periods: Vec<NaiveDate> = part.iter().map(|(_, p)| *p).collect();
        let rows: Vec<(String, NaiveDate, String)> = sqlx::query_as(
            "SELECT k.kunci_seri, k.periode, k.record_hash
               FROM UNNEST($3::text[], $4::date[]) AS x(kunci_seri, periode)
               JOIN public.crawl_data_keys k
                 ON k.sumber = $1 AND k.dataset = $2 AND k.kunci_seri = x.kunci_seri AND k.periode = x.periode
              WHERE k.penyimpanan = $5",
        )
        .bind(scope.source_code)
        .bind(scope.dataset_name)
        .bind(series)
        .bind(periods)
        .bind(scope.storage_root)
        .fetch_all(&mut **tx)
        .await
        .map_err(|e| db("baca crawl_data_keys", e))?;
        out.extend(rows.into_iter().map(|(k, p, h)| ((k, p), h)));
    }
    Ok(out)
}

/// Record a run together with the keys it wrote and the keys it saw unchanged: all of it or nothing.
pub async fn commit_run_with_keys(
    mut tx: Transaction<'_, Postgres>,
    scope: DatasetScope<'_>,
    run: &CrawlRunUpsert,
    written: &[(String, NaiveDate, String)],
    seen: &[(String, NaiveDate)],
) -> Result<(), KernelError> {
    upsert_crawl_run(&mut *tx, run).await?;
    for part in written.chunks(BATCH) {
        let series: Vec<&str> = part.iter().map(|(k, _, _)| k.as_str()).collect();
        let periods: Vec<NaiveDate> = part.iter().map(|(_, p, _)| *p).collect();
        let hashes: Vec<&str> = part.iter().map(|(_, _, h)| h.as_str()).collect();
        sqlx::query(
            "INSERT INTO public.crawl_data_keys
                    (sumber, dataset, kunci_seri, periode, record_hash, penyimpanan, first_run_id, last_seen_at)
             SELECT $1, $2, x.kunci_seri, x.periode, x.record_hash, $6, $7, NOW()
               FROM UNNEST($3::text[], $4::date[], $5::text[]) AS x(kunci_seri, periode, record_hash)
             ON CONFLICT (sumber, dataset, kunci_seri, periode) DO UPDATE SET
                    record_hash = EXCLUDED.record_hash, penyimpanan = EXCLUDED.penyimpanan, last_seen_at = NOW()",
        )
        .bind(scope.source_code)
        .bind(scope.dataset_name)
        .bind(series)
        .bind(periods)
        .bind(hashes)
        .bind(scope.storage_root)
        .bind(&run.run_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| db("simpan crawl_data_keys", e))?;
    }
    for part in seen.chunks(BATCH) {
        let series: Vec<&str> = part.iter().map(|(k, _)| k.as_str()).collect();
        let periods: Vec<NaiveDate> = part.iter().map(|(_, p)| *p).collect();
        sqlx::query(
            "UPDATE public.crawl_data_keys k SET last_seen_at = NOW()
               FROM UNNEST($3::text[], $4::date[]) AS x(kunci_seri, periode)
              WHERE k.sumber = $1 AND k.dataset = $2 AND k.kunci_seri = x.kunci_seri AND k.periode = x.periode",
        )
        .bind(scope.source_code)
        .bind(scope.dataset_name)
        .bind(series)
        .bind(periods)
        .execute(&mut *tx)
        .await
        .map_err(|e| db("perbarui last_seen_at crawl_data_keys", e))?;
    }
    tx.commit().await.map_err(|e| db("commit crawl_runs dan crawl_data_keys", e))
}

/// Pieces of the backfill of this dataset that are complete in this storage.
pub async fn finished_backfill_chunks(pool: &PgPool, scope: DatasetScope<'_>) -> Result<Vec<String>, KernelError> {
    sqlx::query_scalar(
        "SELECT potongan FROM public.crawl_backfill_checkpoint WHERE sumber = $1 AND dataset = $2 AND penyimpanan = $3",
    )
    .bind(scope.source_code)
    .bind(scope.dataset_name)
    .bind(scope.storage_root)
    .fetch_all(pool)
    .await
    .map_err(|e| db("baca titik lanjut backfill", e))
}

/// Remember a piece as complete, so a restarted backfill does not fetch it again.
pub async fn finish_backfill_chunk(
    pool: &PgPool,
    scope: DatasetScope<'_>,
    chunk: &str,
    run_id: &str,
) -> Result<(), KernelError> {
    sqlx::query(
        "INSERT INTO public.crawl_backfill_checkpoint (sumber, dataset, potongan, penyimpanan, run_id)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (sumber, dataset, potongan, penyimpanan)
         DO UPDATE SET run_id = EXCLUDED.run_id, selesai_pada = NOW()",
    )
    .bind(scope.source_code)
    .bind(scope.dataset_name)
    .bind(chunk)
    .bind(scope.storage_root)
    .bind(run_id)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| db("simpan titik lanjut backfill", e))
}

/// Those of `sources` without a scheduled run on `day` (WIB), in the given order.
///
/// Read under the slot lock, this keeps a restart or a second instance from running a slot twice.
pub async fn sources_without_scheduled_run(
    pool: &PgPool,
    sources: &[String],
    day: NaiveDate,
) -> Result<Vec<String>, KernelError> {
    let done: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT sumber::text FROM public.crawl_runs
          WHERE pemicu = 'JADWAL' AND crawl_date = $1 AND sumber = ANY($2)",
    )
    .bind(day)
    .bind(sources)
    .fetch_all(pool)
    .await
    .map_err(|e| db("baca slot terjadwal crawl_runs", e))?;
    Ok(sources.iter().filter(|s| !done.contains(s)).cloned().collect())
}
