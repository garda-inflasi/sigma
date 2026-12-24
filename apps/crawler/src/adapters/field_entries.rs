//! Field price entries sync reading strictly from PostgreSQL view `ml.v_raw_harga`
//! (respects `pg-app`/`pg-ml` isolation) and emitting Zone 1 ZSTD Parquet + `crawl_runs`.

use std::collections::BTreeMap;

use chrono::Utc;
use crawler_core::config::source_specs::FIELD_ENTRIES_DATASET;
use crawler_core::domain::{
    CrawlerError, DataPoint, FieldSyncOutcome, Frequency, SourceStatus, TimeSeriesSpec, TriggerType,
};
use crawler_core::schema::sha256_hex;
use crawler_core::validation::validate_price;
use pg_shared::{
    CrawlDetails, CrawlRunUpsert, RawHargaViewRow, newest_stored_source_sha, read_raw_harga_view, upsert_crawl_run,
};
use serde_json::json;
use sqlx::PgPool;

use crate::storage::Zone1ParquetWriter;

/// Convert validated `ml.v_raw_harga` rows into Zone 1 `DataPoint`s.
pub fn field_rows_to_points(rows: &[RawHargaViewRow]) -> (Vec<DataPoint>, usize) {
    let mut points = Vec::new();
    let mut rejected = 0usize;

    for row in rows {
        if validate_price(f64::from(row.harga), 0.0, "", "").is_some() {
            rejected += 1;
            continue;
        }
        let group = format!("{}:{}:{}", row.komoditas_kode, row.kabupaten_kode, row.tipe);
        let series = TimeSeriesSpec {
            source_code: "LAPANGAN".into(),
            dataset_name: FIELD_ENTRIES_DATASET.0.into(),
            collection: FIELD_ENTRIES_DATASET.1.into(),
            series_key: format!("{group}:E{}", row.id),
            indicator: format!("harga_{}_{}", row.tipe.to_lowercase(), row.komoditas_kode),
            unit: "Rp/unit".into(),
            frequency: Frequency::Daily,
            commodity_code: Some(row.komoditas_kode.clone()),
            regency_code: Some(row.kabupaten_kode.clone()),
            source_url: "postgres://ml.v_raw_harga".into(),
            validation_status: row.status.clone(),
        };
        let mut attrs = BTreeMap::new();
        attrs.insert("entri_id".into(), json!(row.id));
        attrs.insert("deret".into(), json!(group));
        attrs.insert("pasar_id".into(), json!(row.pasar_id));
        attrs.insert("tipe".into(), json!(row.tipe));
        points.push(DataPoint::fresh(
            series,
            row.tanggal,
            f64::from(row.harga),
            "postgres://ml.v_raw_harga",
            attrs,
        ));
    }

    (points, rejected)
}

/// Hash of what the entries say; the time of the sync is not part of it. Empty without entries.
fn entries_sha(points: &[DataPoint]) -> String {
    if points.is_empty() {
        return String::new();
    }
    let mut lines: Vec<String> = points
        .iter()
        .map(|p| {
            let s = &p.series;
            format!("{}|{}|{:?}|{}|{:?}", s.series_key, p.period, p.value, s.validation_status, p.attributes)
        })
        .collect();
    lines.sort_unstable();
    sha256_hex(lines.join("\n").as_bytes())
}

/// Execute one read-only `ml.v_raw_harga` -> ZSTD Parquet Zone 1 + `public.crawl_runs` sync.
pub async fn sync_field_entries(
    pool: &PgPool,
    writer: &Zone1ParquetWriter,
    trigger: TriggerType,
) -> Result<FieldSyncOutcome, CrawlerError> {
    let now_utc = Utc::now();
    let local_wib = match chrono::FixedOffset::east_opt(7 * 3600) {
        Some(tz) => now_utc.with_timezone(&tz),
        None => now_utc.fixed_offset(),
    };
    let crawl_date = local_wib.date_naive();
    let crawl_date_str = crawl_date.format("%Y-%m-%d").to_string();
    let hour = local_wib.format("%H").to_string();
    let run_id = format!("{crawl_date_str}T{hour}:LAPANGAN:{}:{}", FIELD_ENTRIES_DATASET.0, trigger.as_str());

    let rows = read_raw_harga_view(pool)
        .await
        .map_err(|e| CrawlerError::HttpFetch(format!("gagal membaca ml.v_raw_harga: {e}")))?;

    let (points, rejected) = field_rows_to_points(&rows);
    let mut s3_prefix = String::new();
    let mut sha = String::new();
    let mut last_date = points.iter().map(|p| p.period).max();
    let source_sha = entries_sha(&points);
    // This runs every hour. Unchanged entries are not stored again: a new file would look like new prices to train on.
    let unchanged = !points.is_empty()
        && newest_stored_source_sha(pool, "LAPANGAN", FIELD_ENTRIES_DATASET.0, &writer.storage_root())
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(error = %e, "entri lapangan sebelumnya tidak terbaca; disimpan lagi");
                None
            })
            .is_some_and(|stored| stored == source_sha);

    if !points.is_empty() && !unchanged && writer.has_backend() {
        let written = writer
            .write_run(
                &run_id,
                "LAPANGAN",
                FIELD_ENTRIES_DATASET.0,
                &crawl_date_str,
                now_utc,
                &points,
                false,
            )
            .await?;
        s3_prefix = written.s3_prefix;
        sha = written.payload_sha256;
        last_date = written.last_available_date;
    }

    let written = if unchanged { 0 } else { points.len() };
    let status = if points.is_empty() {
        SourceStatus::StaleCarriedForward
    } else if unchanged {
        SourceStatus::SkippedDuplicate
    } else {
        SourceStatus::Fresh
    };
    let message = format!(
        "entri sah {}, ditulis {}, ditolak {}",
        rows.len(),
        written,
        rejected
    );

    if let Err(e) = upsert_crawl_run(
        pool,
        &CrawlRunUpsert {
            run_id: run_id.clone(),
            crawler: crawler_core::CRAWLER_NAME.into(),
            source_code: "LAPANGAN".into(),
            dataset_name: FIELD_ENTRIES_DATASET.0.into(),
            crawl_date,
            started_at: now_utc,
            finished_at: Some(Utc::now()),
            status: status.as_pg_crawl_run_status().into(),
            new_count: written as i32,
            carried_forward_count: 0,
            duplicate_count: (points.len() - written) as i32,
            last_available_date: last_date,
            s3_prefix,
            schema_version: crawler_core::SCHEMA_VERSION.into(),
            payload_sha256: sha,
            source_sha256: source_sha,
            details: CrawlDetails::default(),
            message: message.clone(),
            trigger: trigger.as_str().into(),
        },
    )
    .await
    {
        tracing::warn!(error = %e, "gagal mencatat LAPANGAN run ke crawl_runs");
    }

    Ok(FieldSyncOutcome {
        run_id,
        status,
        written_count: written,
        deleted_count: 0,
        rejected_count: rejected,
        carried_forward_count: 0,
        message,
    })
}
