//! Finds the raw Parquet a live cycle must read, using PostgreSQL `crawl_runs` as the source of truth.
//!
//! The bucket may be shared between environments (local and staging write the same `raw/` prefix), so
//! an object is only trusted when *this* database recorded the run that wrote it, and only when its
//! SHA-256 matches that record. Scanning the bucket for "the newest file" would let one environment
//! train on, and publish, another environment's data.

use std::collections::BTreeSet;

use chrono::{NaiveDate, TimeDelta};
use ml_domain::errors::DomainError;
use sqlx::{PgPool, Row};

use crate::artifact_store::AsyncObjectStore;
use crate::medallion::decode_raw_prices_parquet;
use crate::schemas::RawPriceRecord;

/// Price sources in the order used to pick the primary source of a series.
pub const PRICE_SOURCES: &[&str] = &["PIHPS", "SP2KP", "BAPANAS", "LAPANGAN"];
/// Historical weather. BMKG only publishes forecasts, which must never enter training features.
pub const WEATHER_SOURCES: &[&str] = &["OPEN_METEO"];
/// Each run of these sources stores a full snapshot, so only the newest one is needed.
const SNAPSHOT_SOURCES: &[&str] = &["LAPANGAN"];

/// A run holds only the rows that were new to it, so a year of daily runs is needed to rebuild a year of prices.
const MAX_RUNS_PER_DATASET: usize = 600;
/// Averages of provinces and distances to a ceiling price: official figures, but no regency prices to train on. The
/// last three repeat the prices of `sp2kp_kemendag_harian` per market, variant and ceiling price.
pub const NON_PRICE_DATASETS: &[&str] = &[
    "sp2kp_peta_provinsi",
    "sp2kp_het_ha_aceh",
    "sp2kp_harga_pasar_aceh",
    "sp2kp_harga_variant_aceh",
    "sp2kp_tabulasi_harga_aceh",
];
/// Isolated prefix of synthetic `--seed-shadow` data; never valid input for a live cycle.
const SHADOW_MARKER: &str = "_shadow/";
const SHADOW_CRAWLER: &str = "mlv2-shadow-seed";

/// One `FRESH` crawl run recorded in `public.crawl_runs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawRun {
    pub run_id: String,
    pub sumber: String,
    pub dataset: String,
    pub crawl_date: NaiveDate,
    pub s3_prefix: String,
    /// SHA-256 of the Parquet object; empty when the run did not record it.
    pub sha256: String,
}

/// Bucket layout needed to turn a run into an object key.
#[derive(Debug, Clone, Copy)]
pub struct RawLocation<'a> {
    pub bucket: &'a str,
    pub raw_prefix: &'a str,
}

/// Records decoded from the usable runs, plus what was read and what was refused.
#[derive(Debug, Default)]
pub struct RawBatch {
    pub records: Vec<RawPriceRecord>,
    pub keys: Vec<String>,
    pub rejected: Vec<String>,
    /// Runs whose turn is over: read, or not usable now or later. A run that failed on a storage error is not here.
    pub settled: Vec<RawRun>,
}

/// Runs that no successful training has settled yet. Compared by run and hash, not by time, so a run that is
/// committed late, or written again under the same id, is never missed.
pub async fn unsettled_runs(pool: &PgPool, runs: &[RawRun]) -> Result<Vec<RawRun>, DomainError> {
    let known: BTreeSet<(String, String)> =
        sqlx::query_as("SELECT crawl_run_id, payload_sha256 FROM public.ml_training_inputs")
            .fetch_all(pool)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal membaca ml_training_inputs: {e}")))?
            .into_iter()
            .collect();
    Ok(runs.iter().filter(|r| !known.contains(&(r.run_id.clone(), r.sha256.clone()))).cloned().collect())
}

/// Remember the runs a successful training has settled.
pub async fn settle_runs(pool: &PgPool, runs: &[RawRun]) -> Result<(), DomainError> {
    let (ids, hashes): (Vec<&str>, Vec<&str>) = runs.iter().map(|r| (r.run_id.as_str(), r.sha256.as_str())).unzip();
    sqlx::query(
        "INSERT INTO public.ml_training_inputs (crawl_run_id, payload_sha256)
         SELECT DISTINCT ON (id) id, sha FROM unnest($1::text[], $2::text[]) AS t(id, sha)
         ON CONFLICT (crawl_run_id) DO UPDATE
            SET payload_sha256 = EXCLUDED.payload_sha256, dilatih_pada = now()",
    )
    .bind(ids)
    .bind(hashes)
    .execute(pool)
    .await
    .map(|_| ())
    .map_err(|e| DomainError::Storage(format!("gagal menyimpan ml_training_inputs: {e}")))
}

/// List `FRESH` runs with new rows about the last `history_days` days, newest first, without synthetic shadow data.
///
/// What counts is the newest day a run has data for, not when it ran: a backfill of recent months is history the
/// cycle needs, one of years ago is not. The limit is per dataset, so a large backfill never hides another dataset.
pub async fn list_fresh_runs(
    pool: &PgPool,
    sources: &[&str],
    today: NaiveDate,
    history_days: i64,
) -> Result<Vec<RawRun>, DomainError> {
    let sources: Vec<String> = sources.iter().map(|s| (*s).to_string()).collect();
    let rows = sqlx::query(
        r#"
        SELECT run_id, sumber, dataset, crawl_date, s3_prefix, trim(payload_sha256) AS sha256
        FROM (
            SELECT *, row_number() OVER (
                PARTITION BY sumber, dataset ORDER BY selesai DESC NULLS LAST, created_at DESC
            ) AS urutan
            FROM public.crawl_runs
            WHERE status = 'FRESH'
              AND jumlah_baru > 0
              AND sumber = ANY($1)
              AND COALESCE(last_available_date, crawl_date) >= $2
              AND dataset <> ALL($6)
              AND crawler <> $3
              AND position($4 IN s3_prefix) = 0
        ) terbaru
        WHERE urutan <= $5
        ORDER BY selesai DESC NULLS LAST, created_at DESC
        "#,
    )
    .bind(&sources)
    .bind(today - TimeDelta::days(history_days))
    .bind(SHADOW_CRAWLER)
    .bind(SHADOW_MARKER)
    .bind(MAX_RUNS_PER_DATASET as i64)
    .bind(NON_PRICE_DATASETS)
    .fetch_all(pool)
    .await
    .map_err(|e| DomainError::Storage(format!("gagal membaca crawl_runs: {e}")))?;

    rows.into_iter()
        .map(|r| {
            Ok(RawRun {
                run_id: r.try_get("run_id")?,
                sumber: r.try_get("sumber")?,
                dataset: r.try_get("dataset")?,
                crawl_date: r.try_get("crawl_date")?,
                s3_prefix: r.try_get("s3_prefix")?,
                sha256: r.try_get("sha256")?,
            })
        })
        .collect::<Result<_, sqlx::Error>>()
        .map_err(|e| DomainError::Storage(format!("baris crawl_runs tidak terbaca: {e}")))
}

/// Accept only a Parquet object inside the raw zone; synthetic and traversal keys are refused.
pub fn validate_raw_key(key: &str, raw_prefix: &str) -> Result<(), DomainError> {
    let root = format!("{}/", raw_prefix.trim_matches('/'));
    let ok = key.starts_with(&root)
        && key.ends_with(".parquet")
        && !key.contains("..")
        && !key.contains(SHADOW_MARKER);
    if ok {
        Ok(())
    } else {
        Err(DomainError::InvalidPayload(format!(
            "raw_key harus berkas .parquet di bawah '{root}' dan bukan data shadow"
        )))
    }
}

/// Object key (file or folder) named by a run, or `None` when it lives in another bucket.
fn run_location(run: &RawRun, loc: RawLocation<'_>) -> Option<String> {
    let recorded = run.s3_prefix.trim();
    if recorded.is_empty() {
        return Some(format!(
            "{}/sumber={}/dataset={}/dt={}/run_id={}/",
            loc.raw_prefix.trim_matches('/'),
            run.sumber,
            run.dataset,
            run.crawl_date.format("%Y-%m-%d"),
            run.run_id
        ));
    }
    match recorded.strip_prefix("s3://") {
        Some(rest) => rest
            .strip_prefix(loc.bucket)
            .and_then(|r| r.strip_prefix('/'))
            .map(str::to_string),
        None => (!recorded.starts_with('/')).then(|| recorded.to_string()),
    }
}

/// Parquet keys of one run: the recorded file, the crawler's single part, or a folder listing.
async fn run_keys(store: &dyn AsyncObjectStore, location: &str) -> Result<Vec<String>, DomainError> {
    if location.ends_with(".parquet") {
        return Ok(vec![location.to_string()]);
    }
    let keys = store.list_keys(location).await?;
    Ok(keys.into_iter().filter(|k| k.ends_with(".parquet")).collect())
}

/// Read every usable run. A run that cannot be verified is reported and skipped, not fatal.
pub async fn load_runs(
    store: &dyn AsyncObjectStore,
    loc: RawLocation<'_>,
    runs: &[RawRun],
) -> RawBatch {
    let mut batch = RawBatch::default();
    let mut elsewhere = 0usize;
    let mut snapshots_done: BTreeSet<(&str, &str)> = BTreeSet::new();

    for run in runs {
        let is_snapshot = SNAPSHOT_SOURCES.contains(&run.sumber.as_str());
        let series = (run.sumber.as_str(), run.dataset.as_str());
        if is_snapshot && snapshots_done.contains(&series) {
            batch.settled.push(run.clone());
            continue;
        }
        let Some(location) = run_location(run, loc) else {
            elsewhere += 1;
            batch.settled.push(run.clone());
            continue;
        };
        match read_run(store, &location, &run.sha256).await {
            Ok((keys, records)) => {
                batch.keys.extend(keys);
                batch.records.extend(records);
                batch.settled.push(run.clone());
                if is_snapshot {
                    snapshots_done.insert(series);
                }
            }
            Err(refused) => {
                if !refused.retry {
                    batch.settled.push(run.clone());
                }
                batch.rejected.push(format!("{}: {}", run.run_id, refused.reason));
            }
        }
    }
    // One line for all of them: after a bucket change this is every older run, in every cycle.
    if elsewhere > 0 {
        batch.rejected.push(format!(
            "{elsewhere} run lama tersimpan di bucket lain, bukan '{}'; jalankan crawl atau backfill ulang",
            loc.bucket
        ));
    }
    batch
}

/// Why a run was not read, and whether the next cycle may succeed.
struct Refused {
    reason: String,
    retry: bool,
}

impl Refused {
    fn storage(e: DomainError) -> Self {
        Self { reason: e.to_string(), retry: true }
    }
    fn for_good(reason: String) -> Self {
        Self { reason, retry: false }
    }
}

async fn read_run(
    store: &dyn AsyncObjectStore,
    location: &str,
    expected_sha: &str,
) -> Result<(Vec<String>, Vec<RawPriceRecord>), Refused> {
    let keys = run_keys(store, location).await.map_err(Refused::storage)?;
    if keys.is_empty() {
        return Err(Refused::for_good(format!("tidak ada berkas .parquet di '{location}'")));
    }
    // The recorded hash describes a single file.
    let verify = !expected_sha.is_empty() && keys.len() == 1;
    let mut records = Vec::new();
    for key in &keys {
        let obj = store.get_bytes(key).await.map_err(Refused::storage)?;
        if verify && obj.sha256 != expected_sha {
            return Err(Refused::for_good(format!(
                "hash '{key}' tidak cocok dengan crawl_runs (ditimpa lingkungan lain?)"
            )));
        }
        records.extend(decode_raw_prices_parquet(obj.bytes).map_err(|e| Refused::for_good(e.to_string()))?);
    }
    Ok((keys, records))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::artifact_store::{InMemoryObjectStore, sha256_hex};
    use crate::medallion::encode_raw_prices_parquet;
    use chrono::Utc;
    use ml_domain::enums::SourceStatus;

    const LOC: RawLocation<'static> = RawLocation { bucket: "b", raw_prefix: "raw" };

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 21).unwrap()
    }

    async fn put(store: &InMemoryObjectStore, key: &str, sumber: &str, nilai: f64) -> String {
        let rec = RawPriceRecord {
            record_id: "r".into(),
            sumber: sumber.into(),
            dataset: "d".into(),
            kunci_seri: "BRS-MED:1171".into(),
            indikator: "harga".into(),
            komoditas_kode: Some("BRS-MED".into()),
            kabupaten_kode: Some("1171".into()),
            satuan: "Rp/kg".into(),
            frekuensi: "HARIAN".into(),
            periode: day(),
            nilai: Some(nilai),
            is_carried_forward: false,
            last_available_date: None,
            crawled_at: Utc::now(),
            crawl_date: "2026-12-21".into(),
            source_status: SourceStatus::Fresh,
            run_id: "R".into(),
            jenis_data: "HISTORIS".into(),
            status_validasi: None,
        };
        let bytes = encode_raw_prices_parquet(&[rec]).unwrap();
        let sha = sha256_hex(&bytes);
        store.put_bytes(key, bytes).await.unwrap();
        sha
    }

    fn run(id: &str, sumber: &str, prefix: &str, sha: &str) -> RawRun {
        RawRun {
            run_id: id.into(),
            sumber: sumber.into(),
            dataset: "d".into(),
            crawl_date: day(),
            s3_prefix: prefix.into(),
            sha256: sha.into(),
        }
    }

    #[tokio::test]
    async fn resolves_folder_file_and_missing_prefix() {
        let store = InMemoryObjectStore::default();
        let a = put(&store, "raw/a/run_id=A/part-000.parquet", "PIHPS", 1.0).await;
        let b = put(&store, "raw/b/run_id=B/part-000.parquet", "PIHPS", 2.0).await;
        let c = put(&store, "raw/sumber=PIHPS/dataset=d/dt=2026-12-21/run_id=C/part-000.parquet", "PIHPS", 3.0).await;
        let batch = load_runs(
            &store,
            LOC,
            &[
                run("A", "PIHPS", "s3://b/raw/a/run_id=A/", &a),
                run("B", "PIHPS", "raw/b/run_id=B/part-000.parquet", &b),
                run("C", "PIHPS", "", &c),
            ],
        )
        .await;
        assert_eq!(batch.records.len(), 3, "{:?}", batch.rejected);
        assert!(batch.rejected.is_empty());
    }

    #[tokio::test]
    async fn refuses_objects_this_database_did_not_write() {
        let store = InMemoryObjectStore::default();
        // Same hourly run_id in two environments: the other one overwrote the shared object.
        put(&store, "raw/x/run_id=X/part-000.parquet", "LAPANGAN", 9.0).await;
        let batch = load_runs(
            &store,
            LOC,
            &[
                run("X", "LAPANGAN", "s3://b/raw/x/run_id=X/", &"0".repeat(64)),
                run("Y", "PIHPS", "s3://bucket-lain/raw/x/run_id=X/", ""),
            ],
        )
        .await;
        assert!(batch.records.is_empty());
        assert_eq!(batch.rejected.len(), 2);
    }

    #[tokio::test]
    async fn snapshot_source_reads_only_the_newest_usable_run() {
        let store = InMemoryObjectStore::default();
        let ok = put(&store, "raw/2/part-000.parquet", "LAPANGAN", 2.0).await;
        let old = put(&store, "raw/1/part-000.parquet", "LAPANGAN", 1.0).await;
        let batch = load_runs(
            &store,
            LOC,
            &[
                run("3", "LAPANGAN", "s3://b/raw/3/", ""),
                run("2", "LAPANGAN", "s3://b/raw/2/", &ok),
                run("1", "LAPANGAN", "s3://b/raw/1/", &old),
            ],
        )
        .await;
        assert_eq!(batch.records.len(), 1);
        assert_eq!(batch.records[0].nilai, Some(2.0));
        assert_eq!(batch.rejected.len(), 1, "run tanpa berkas dilaporkan");
        assert_eq!(batch.settled.len(), 3, "tidak ada yang memicu latihan ulang di siklus berikutnya");
    }

    #[test]
    fn raw_key_must_stay_inside_the_raw_zone() {
        assert!(validate_raw_key("raw/sumber=PIHPS/part-000.parquet", "raw").is_ok());
        for bad in [
            "_shadow/mlv2/raw/x.parquet",
            "raw/_shadow/x.parquet",
            "raw/../models/x.parquet",
            "models/x.parquet",
            "raw/x.json",
        ] {
            assert!(validate_raw_key(bad, "raw").is_err(), "{bad}");
        }
    }
}
