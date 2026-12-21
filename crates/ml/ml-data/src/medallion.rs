//! Medallion Hive-partitioned path builders and zstd Parquet serialization helpers.
//!
//! All 4 zones use explicit prefixes so single-bucket S3 providers (e.g. Cloudflare R2) never
//! mix raw crawler data, delta staging, trained artifacts, and serving archives.

use std::sync::Arc;

use arrow_array::{Array, BooleanArray, Float64Array, RecordBatch, StringArray};
use bytes::Bytes;
use chrono::{DateTime, NaiveDate, Utc};
use ml_domain::constants::{
    S3_PREFIX_GOLD_DELTA, S3_PREFIX_GOLD_SERVING, S3_PREFIX_GOLD_SNAPSHOTS, S3_PREFIX_MEMORY,
    S3_PREFIX_MODELS, S3_PREFIX_RAW, S3_PREFIX_SILVER,
};
use ml_domain::enums::SourceStatus;
use ml_domain::errors::DomainError;
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;

use crate::schemas::{RawPriceRecord, SilverPriceRow, parse_iso_date, raw_price_arrow_schema, silver_price_arrow_schema};

/// Zona 1 (RAW): immutable crawler Parquet partition path.
pub fn raw_parquet_key(sumber: &str, dataset: &str, dt_wib: &str, run_id: &str, part: usize) -> String {
    format!("{S3_PREFIX_RAW}/sumber={sumber}/dataset={dataset}/dt={dt_wib}/run_id={run_id}/part-{part:03}.parquet")
}

/// Zona 1 (RAW): crawler run manifest path.
pub fn raw_manifest_key(run_id: &str) -> String {
    format!("{S3_PREFIX_RAW}/_manifests/run_id={run_id}.json")
}

/// Zona 2 (SILVER): cleaned Silver Parquet path.
pub fn silver_parquet_key(name: &str) -> String {
    format!("{S3_PREFIX_SILVER}/{name}")
}

/// Zona 2 (GOLD DELTA): only new rows after `last_trained_watermark`.
pub fn gold_delta_key(batch_id: &str, name: &str) -> String {
    format!("{S3_PREFIX_GOLD_DELTA}/batch_id={batch_id}/{name}")
}

/// Zona 2 (GOLD SNAPSHOT): full snapshot for scheduled/drift-triggered full retrains.
pub fn gold_snapshot_key(dt_wib: &str, name: &str) -> String {
    format!("{S3_PREFIX_GOLD_SNAPSHOTS}/dt={dt_wib}/{name}")
}

/// Zona 3 (TRAINED): active atomic manifest pointer.
pub fn models_active_manifest_key() -> String {
    format!("{S3_PREFIX_MODELS}/manifests/active.json")
}

/// Zona 3 (TRAINED): trained watermark ledger path.
pub fn models_ledger_key() -> String {
    format!("{S3_PREFIX_MODELS}/trained_ledger.parquet")
}

/// Zona 3 (MEMORY): append-only vector shard prefix for target 500k RAG (`USearch` + `safetensors` + `parquet`).
pub fn memory_shard_prefix(dt_wib: &str, shard_id: &str) -> String {
    format!("{S3_PREFIX_MEMORY}/shards/dt={dt_wib}_{shard_id}")
}

/// Zona 4 (COLD ARCHIVE): permanent serving Parquet path.
pub fn serving_archive_key(dt_wib: &str, cycle_id: &str, name: &str) -> String {
    format!("{S3_PREFIX_GOLD_SERVING}/dt={dt_wib}/cycle_id={cycle_id}/{name}")
}

fn zstd_writer_props() -> WriterProperties {
    WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .build()
}

/// Serialize raw price records into zstd-compressed Parquet bytes.
pub fn encode_raw_prices_parquet(rows: &[RawPriceRecord]) -> Result<Bytes, DomainError> {
    let schema = raw_price_arrow_schema();
    let record_ids: Vec<&str> = rows.iter().map(|r| r.record_id.as_str()).collect();
    let sumber: Vec<&str> = rows.iter().map(|r| r.sumber.as_str()).collect();
    let dataset: Vec<&str> = rows.iter().map(|r| r.dataset.as_str()).collect();
    let kunci_seri: Vec<&str> = rows.iter().map(|r| r.kunci_seri.as_str()).collect();
    let indikator: Vec<&str> = rows.iter().map(|r| r.indikator.as_str()).collect();
    let kom: Vec<Option<&str>> = rows.iter().map(|r| r.komoditas_kode.as_deref()).collect();
    let kab: Vec<Option<&str>> = rows.iter().map(|r| r.kabupaten_kode.as_deref()).collect();
    let satuan: Vec<&str> = rows.iter().map(|r| r.satuan.as_str()).collect();
    let freq: Vec<&str> = rows.iter().map(|r| r.frekuensi.as_str()).collect();
    let periode: Vec<String> = rows.iter().map(|r| r.periode.format("%Y-%m-%d").to_string()).collect();
    let nilai: Vec<Option<f64>> = rows.iter().map(|r| r.nilai).collect();
    let cf: Vec<bool> = rows.iter().map(|r| r.is_carried_forward).collect();
    let last_avail: Vec<Option<String>> = rows
        .iter()
        .map(|r| r.last_available_date.map(|d| d.format("%Y-%m-%d").to_string()))
        .collect();
    let crawled_at: Vec<String> = rows.iter().map(|r| r.crawled_at.to_rfc3339()).collect();
    let crawl_date: Vec<&str> = rows.iter().map(|r| r.crawl_date.as_str()).collect();
    let status: Vec<&str> = rows
        .iter()
        .map(|r| match r.source_status {
            SourceStatus::Fresh => "FRESH",
            SourceStatus::StaleCarriedForward => "STALE_CARRIED_FORWARD",
            SourceStatus::Error => "ERROR",
        })
        .collect();
    let run_id: Vec<&str> = rows.iter().map(|r| r.run_id.as_str()).collect();
    let jenis: Vec<&str> = rows.iter().map(|r| r.jenis_data.as_str()).collect();
    let validasi: Vec<Option<&str>> = rows.iter().map(|r| r.status_validasi.as_deref()).collect();

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(record_ids)),
            Arc::new(StringArray::from(sumber)),
            Arc::new(StringArray::from(dataset)),
            Arc::new(StringArray::from(kunci_seri)),
            Arc::new(StringArray::from(indikator)),
            Arc::new(StringArray::from(kom)),
            Arc::new(StringArray::from(kab)),
            Arc::new(StringArray::from(satuan)),
            Arc::new(StringArray::from(freq)),
            Arc::new(StringArray::from(periode)),
            Arc::new(Float64Array::from(nilai)),
            Arc::new(BooleanArray::from(cf)),
            Arc::new(StringArray::from(last_avail)),
            Arc::new(StringArray::from(crawled_at)),
            Arc::new(StringArray::from(crawl_date)),
            Arc::new(StringArray::from(status)),
            Arc::new(StringArray::from(run_id)),
            Arc::new(StringArray::from(jenis)),
            Arc::new(StringArray::from(validasi)),
        ],
    )
    .map_err(|e| DomainError::Storage(format!("gagal membangun Arrow batch raw: {e}")))?;

    let mut buf = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut buf, schema, Some(zstd_writer_props()))
        .map_err(|e| DomainError::Storage(format!("gagal membuat Parquet writer: {e}")))?;
    writer
        .write(&batch)
        .map_err(|e| DomainError::Storage(format!("gagal menulis Parquet batch: {e}")))?;
    writer
        .close()
        .map_err(|e| DomainError::Storage(format!("gagal menutup Parquet writer: {e}")))?;
    Ok(Bytes::from(buf))
}

/// Decode zstd Parquet bytes back into typed [`RawPriceRecord`] entries.
///
/// Supports both the canonical 18-column crawler Zone 1 schema (`parquet_raw_writer` / `crawler-core`)
/// and the legacy 19-column `ml-data` internal schema.
pub fn decode_raw_prices_parquet(bytes: Bytes) -> Result<Vec<RawPriceRecord>, DomainError> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(bytes)
        .map_err(|e| DomainError::Storage(format!("gagal membaca Parquet: {e}")))?
        .build()
        .map_err(|e| DomainError::Storage(format!("gagal membangun Parquet reader: {e}")))?;

    let mut out = Vec::new();
    for batch_res in reader {
        let batch = batch_res.map_err(|e| DomainError::Storage(format!("gagal baca batch Parquet: {e}")))?;
        let schema = batch.schema();
        if schema.index_of("record_id").is_err() && schema.index_of("atribut_json").is_ok() {
            decode_zone1_18col_batch(&batch, &mut out)?;
            continue;
        }
        let col_str = |i: usize| -> Result<&StringArray, DomainError> {
            batch
                .column(i)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| DomainError::Storage(format!("kolom {i} bukan Utf8")))
        };
        let col_f64 = batch
            .column(10)
            .as_any()
            .downcast_ref::<Float64Array>()
            .ok_or_else(|| DomainError::Storage("kolom nilai bukan Float64".into()))?;
        let col_cf = batch
            .column(11)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .ok_or_else(|| DomainError::Storage("kolom is_carried_forward bukan Boolean".into()))?;

        let (c0, c1, c2, c3, c4, c5, c6, c7, c8, c9) = (
            col_str(0)?,
            col_str(1)?,
            col_str(2)?,
            col_str(3)?,
            col_str(4)?,
            col_str(5)?,
            col_str(6)?,
            col_str(7)?,
            col_str(8)?,
            col_str(9)?,
        );
        let (c12, c13, c14, c15, c16, c17, c18) = (
            col_str(12)?,
            col_str(13)?,
            col_str(14)?,
            col_str(15)?,
            col_str(16)?,
            col_str(17)?,
            col_str(18)?,
        );

        for row in 0..batch.num_rows() {
            let status = match c15.value(row) {
                "FRESH" => SourceStatus::Fresh,
                "STALE_CARRIED_FORWARD" => SourceStatus::StaleCarriedForward,
                _ => SourceStatus::Error,
            };
            let last_avail = if c12.is_null(row) {
                None
            } else {
                Some(parse_iso_date(c12.value(row))?)
            };
            let crawled_at = DateTime::parse_from_rfc3339(c13.value(row))
                .map_err(|e| DomainError::InvalidPayload(format!("crawled_at tidak valid: {e}")))?
                .with_timezone(&Utc);
            out.push(RawPriceRecord {
                record_id: c0.value(row).into(),
                sumber: c1.value(row).into(),
                dataset: c2.value(row).into(),
                kunci_seri: c3.value(row).into(),
                indikator: c4.value(row).into(),
                komoditas_kode: (!c5.is_null(row)).then(|| c5.value(row).into()),
                kabupaten_kode: (!c6.is_null(row)).then(|| c6.value(row).into()),
                satuan: c7.value(row).into(),
                frekuensi: c8.value(row).into(),
                periode: parse_iso_date(c9.value(row))?,
                nilai: (!col_f64.is_null(row)).then(|| col_f64.value(row)),
                is_carried_forward: col_cf.value(row),
                last_available_date: last_avail,
                crawled_at,
                crawl_date: c14.value(row).into(),
                source_status: status,
                run_id: c16.value(row).into(),
                jenis_data: c17.value(row).into(),
                status_validasi: (!c18.is_null(row)).then(|| c18.value(row).into()),
            });
        }
    }
    Ok(out)
}

fn decode_zone1_18col_batch(
    batch: &RecordBatch,
    out: &mut Vec<RawPriceRecord>,
) -> Result<(), DomainError> {
    let schema = batch.schema();
    let get_str = |name: &str| -> Result<&StringArray, DomainError> {
        let idx = schema
            .index_of(name)
            .map_err(|e| DomainError::Storage(format!("kolom '{name}' hilang: {e}")))?;
        batch
            .column(idx)
            .as_any()
            .downcast_ref::<StringArray>()
            .ok_or_else(|| DomainError::Storage(format!("kolom '{name}' bukan Utf8")))
    };
    let nilai_idx = schema
        .index_of("nilai")
        .map_err(|e| DomainError::Storage(format!("kolom 'nilai' hilang: {e}")))?;
    let nilai_col = batch
        .column(nilai_idx)
        .as_any()
        .downcast_ref::<Float64Array>()
        .ok_or_else(|| DomainError::Storage("kolom 'nilai' bukan Float64".into()))?;
    let cf_idx = schema
        .index_of("is_carried_forward")
        .map_err(|e| DomainError::Storage(format!("kolom 'is_carried_forward' hilang: {e}")))?;
    let cf_col = batch
        .column(cf_idx)
        .as_any()
        .downcast_ref::<BooleanArray>()
        .ok_or_else(|| DomainError::Storage("kolom 'is_carried_forward' bukan Boolean".into()))?;

    let kunci_seri = get_str("kunci_seri")?;
    let sumber = get_str("sumber")?;
    let dataset = get_str("dataset")?;
    let indikator = get_str("indikator")?;
    let komoditas = get_str("komoditas_kode")?;
    let kabupaten = get_str("kabupaten_kode")?;
    let satuan = get_str("satuan")?;
    let frekuensi = get_str("frekuensi")?;
    let periode = get_str("periode")?;
    let jenis_data = get_str("jenis_data")?;
    let crawled_at_col = get_str("crawled_at")?;
    let crawl_date = get_str("crawl_date")?;
    let run_id = get_str("run_id")?;
    let status_validasi = get_str("status_validasi")?;

    for row in 0..batch.num_rows() {
        let p_str = periode.value(row);
        let p_date = parse_iso_date(p_str)?;
        let crawled_at = DateTime::parse_from_rfc3339(crawled_at_col.value(row))
            .map_err(|e| DomainError::InvalidPayload(format!("crawled_at tidak valid: {e}")))?
            .with_timezone(&Utc);
        let is_cf = cf_col.value(row);
        let val = (!nilai_col.is_null(row)).then(|| nilai_col.value(row));
        let source_status = if val.is_none() {
            SourceStatus::Error
        } else if is_cf {
            SourceStatus::StaleCarriedForward
        } else {
            SourceStatus::Fresh
        };
        let src = sumber.value(row);
        let ds = dataset.value(row);
        let ks = kunci_seri.value(row);
        let cd = crawl_date.value(row);
        out.push(raw_zone1_row_to_record(
            format!("{src}:{ds}:{ks}:{p_str}:{cd}"),
            src,
            ds,
            ks,
            indikator.value(row),
            (!komoditas.is_null(row)).then(|| komoditas.value(row).into()),
            (!kabupaten.is_null(row)).then(|| kabupaten.value(row).into()),
            satuan.value(row),
            frekuensi.value(row),
            p_date,
            val,
            is_cf,
            crawled_at,
            cd,
            source_status,
            run_id.value(row),
            jenis_data.value(row),
            (!status_validasi.is_null(row)).then(|| status_validasi.value(row).into()),
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn raw_zone1_row_to_record(
    record_id: String,
    sumber: &str,
    dataset: &str,
    kunci_seri: &str,
    indikator: &str,
    komoditas_kode: Option<String>,
    kabupaten_kode: Option<String>,
    satuan: &str,
    frekuensi: &str,
    periode: NaiveDate,
    nilai: Option<f64>,
    is_carried_forward: bool,
    crawled_at: DateTime<Utc>,
    crawl_date: &str,
    source_status: SourceStatus,
    run_id: &str,
    jenis_data: &str,
    status_validasi: Option<String>,
) -> RawPriceRecord {
    RawPriceRecord {
        record_id,
        sumber: sumber.into(),
        dataset: dataset.into(),
        kunci_seri: kunci_seri.into(),
        indikator: indikator.into(),
        komoditas_kode,
        kabupaten_kode,
        satuan: satuan.into(),
        frekuensi: frekuensi.into(),
        periode,
        nilai,
        is_carried_forward,
        last_available_date: Some(periode),
        crawled_at,
        crawl_date: crawl_date.into(),
        source_status,
        run_id: run_id.into(),
        jenis_data: jenis_data.into(),
        status_validasi,
    }
}

/// Serialize cleaned Silver price rows into zstd Parquet bytes.
pub fn encode_silver_prices_parquet(rows: &[SilverPriceRow]) -> Result<Bytes, DomainError> {
    let schema = silver_price_arrow_schema();
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.kunci_seri.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.sumber.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.komoditas_kode.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.kabupaten_kode.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter()
                    .map(|r| r.periode.format("%Y-%m-%d").to_string())
                    .collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                rows.iter().map(|r| r.nilai).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.satuan.as_str()).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                rows.iter().map(|r| r.weight).collect::<Vec<_>>(),
            )),
            Arc::new(StringArray::from(
                rows.iter().map(|r| r.crawled_at.to_rfc3339()).collect::<Vec<_>>(),
            )),
        ],
    )
    .map_err(|e| DomainError::Storage(format!("gagal membangun Arrow batch silver: {e}")))?;

    let mut buf = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut buf, schema, Some(zstd_writer_props()))
        .map_err(|e| DomainError::Storage(format!("gagal membuat Parquet writer silver: {e}")))?;
    writer
        .write(&batch)
        .map_err(|e| DomainError::Storage(format!("gagal menulis Parquet silver: {e}")))?;
    writer
        .close()
        .map_err(|e| DomainError::Storage(format!("gagal menutup Parquet silver: {e}")))?;
    Ok(Bytes::from(buf))
}

/// Convenience helper for delta batch IDs (`YYYYMMDD_HHMMSS`).
pub fn build_delta_batch_id(ts: DateTime<Utc>, suffix: &str) -> String {
    format!("{}_{}", ts.format("%Y%m%dT%H%M%SZ"), suffix)
}

/// Check that a date stays strictly after an optional trained watermark.
pub fn is_after_watermark(day: NaiveDate, watermark: Option<NaiveDate>) -> bool {
    watermark.map(|wm| day > wm).unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hive_paths_isolate_all_four_zones_under_single_bucket() {
        assert!(raw_parquet_key("PIHPS", "harga", "2026-06-30", "R1", 0).starts_with("raw/sumber=PIHPS/"));
        assert!(silver_parquet_key("silver_prices.parquet").starts_with("silver/"));
        assert!(gold_delta_key("B1", "features.parquet").starts_with("gold/delta/batch_id=B1/"));
        assert!(gold_snapshot_key("2026-06-30", "features.parquet").starts_with("gold/snapshots/dt=2026-06-30/"));
        assert!(serving_archive_key("2026-06-30", "C1", "forecasts.parquet").starts_with("gold/serving/"));
        assert!(models_active_manifest_key().starts_with("models/manifests/"));
        assert!(memory_shard_prefix("2026-06-30", "abc").starts_with("memory/shards/"));
    }

    #[test]
    fn raw_prices_parquet_zstd_roundtrips_cleanly() {
        let day = NaiveDate::from_ymd_opt(2026, 6, 30).unwrap();
        let input = vec![RawPriceRecord {
            record_id: "PIHPS:harga:CBM-KRT:1171:2026-06-30:2026-06-30".into(),
            sumber: "PIHPS".into(),
            dataset: "harga_pangan_harian".into(),
            kunci_seri: "CBM-KRT:1171".into(),
            indikator: "harga".into(),
            komoditas_kode: Some("CBM-KRT".into()),
            kabupaten_kode: Some("1171".into()),
            satuan: "Rp/kg".into(),
            frekuensi: "HARIAN".into(),
            periode: day,
            nilai: Some(42_500.5),
            is_carried_forward: false,
            last_available_date: Some(day),
            crawled_at: Utc::now(),
            crawl_date: "2026-06-30".into(),
            source_status: SourceStatus::Fresh,
            run_id: "R1".into(),
            jenis_data: "HISTORIS".into(),
            status_validasi: None,
        }];
        let encoded = encode_raw_prices_parquet(&input).expect("encode");
        let decoded = decode_raw_prices_parquet(encoded).expect("decode");
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].record_id, input[0].record_id);
        assert_eq!(decoded[0].nilai, input[0].nilai);
        assert_eq!(decoded[0].periode, input[0].periode);
    }
}
