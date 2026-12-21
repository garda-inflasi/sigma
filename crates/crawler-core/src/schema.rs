//! Zone 1 append-only ZSTD Parquet 18-column schema, canonical SHA-256 hashing,
//! Hive-partitioned key builders, and manifest serialization.

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow_array::{Array, BooleanArray, Float64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use bytes::Bytes;
use chrono::{DateTime, NaiveDate, Utc};
use parquet::arrow::ArrowWriter;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::SCHEMA_VERSION;
use crate::domain::entities::{DataPoint, RawCapture};
use crate::domain::errors::CrawlerError;

/// Exact 18-column Arrow schema matching Python `parquet_raw_writer.py`.
pub fn raw_zone1_arrow_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("kunci_seri", DataType::Utf8, false),
        Field::new("sumber", DataType::Utf8, false),
        Field::new("dataset", DataType::Utf8, false),
        Field::new("indikator", DataType::Utf8, false),
        Field::new("komoditas_kode", DataType::Utf8, true),
        Field::new("kabupaten_kode", DataType::Utf8, true),
        Field::new("satuan", DataType::Utf8, false),
        Field::new("frekuensi", DataType::Utf8, false),
        Field::new("periode", DataType::Utf8, false),
        Field::new("nilai", DataType::Float64, true),
        Field::new("is_carried_forward", DataType::Boolean, false),
        Field::new("jenis_data", DataType::Utf8, false),
        Field::new("crawled_at", DataType::Utf8, false),
        Field::new("crawl_date", DataType::Utf8, false),
        Field::new("run_id", DataType::Utf8, false),
        Field::new("status_validasi", DataType::Utf8, false),
        Field::new("url_sumber", DataType::Utf8, false),
        Field::new("atribut_json", DataType::Utf8, false),
    ]))
}

/// One serialized Zone 1 row matching the 18 fixed Parquet columns.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawParquetRow {
    pub kunci_seri: String,
    pub sumber: String,
    pub dataset: String,
    pub indikator: String,
    pub komoditas_kode: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub satuan: String,
    pub frekuensi: String,
    pub periode: String,
    pub nilai: Option<f64>,
    pub is_carried_forward: bool,
    pub jenis_data: String,
    pub crawled_at: String,
    pub crawl_date: String,
    pub run_id: String,
    pub status_validasi: String,
    pub url_sumber: String,
    pub atribut_json: String,
}

/// JSON manifest written alongside each crawler run (`_manifests/run_id=<id>.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunManifest {
    pub run_id: String,
    pub sumber: String,
    pub dataset: String,
    pub crawl_date: String,
    pub parquet_key: String,
    pub schema_version: String,
    pub row_count: usize,
    pub byte_size: usize,
    pub payload_sha256: String,
    pub last_available_date: Option<String>,
    pub written_at: String,
}

/// Build Hive-partitioned append-only Parquet object key (with optional prefix e.g. `""` or `"raw"`).
pub fn build_raw_parquet_key(
    prefix: &str,
    source_code: &str,
    dataset_name: &str,
    crawl_date: &str,
    run_id: &str,
) -> String {
    let src = source_code.trim().to_ascii_uppercase();
    let ds = dataset_name.trim().to_ascii_lowercase();
    let base = format!("sumber={src}/dataset={ds}/dt={crawl_date}/run_id={run_id}/part-000.parquet");
    let p = prefix.trim().trim_matches('/');
    if p.is_empty() {
        base
    } else {
        format!("{p}/{base}")
    }
}

/// Build manifest object key (`[_prefix/]_manifests/run_id=<id>.json`).
pub fn build_manifest_key(prefix: &str, run_id: &str) -> String {
    let base = format!("_manifests/run_id={run_id}.json");
    let p = prefix.trim().trim_matches('/');
    if p.is_empty() {
        base
    } else {
        format!("{p}/{base}")
    }
}

/// Convert validated `DataPoint`s into the 18 fixed Zone 1 Parquet rows.
pub fn serialize_points_to_raw_rows(
    points: &[DataPoint],
    now_utc: DateTime<Utc>,
    crawl_date: &str,
    run_id: &str,
    is_backfill: bool,
) -> Result<Vec<RawParquetRow>, CrawlerError> {
    let crawled_iso = now_utc.to_rfc3339();
    let mut rows = Vec::with_capacity(points.len());
    for p in points {
        let mut attrs = p.attributes.clone();
        if is_backfill {
            attrs.insert("backfill".to_string(), Value::Bool(true));
        }
        let jenis_data = attrs
            .get("jenis_data")
            .and_then(Value::as_str)
            .unwrap_or("REALISASI")
            .to_string();
        let atribut_json = serde_json::to_string(&attrs)
            .map_err(|e| CrawlerError::Serialization(format!("atribut_json gagal: {e}")))?;
        rows.push(RawParquetRow {
            kunci_seri: p.series.series_key.clone(),
            sumber: p.series.source_code.clone(),
            dataset: p.series.dataset_name.clone(),
            indikator: p.series.indicator.clone(),
            komoditas_kode: p.series.commodity_code.clone(),
            kabupaten_kode: p.series.regency_code.clone(),
            satuan: p.series.unit.clone(),
            frekuensi: p.series.frequency.as_str().to_string(),
            periode: p.period.format("%Y-%m-%d").to_string(),
            nilai: p.value,
            is_carried_forward: p.is_carried_forward,
            jenis_data,
            crawled_at: crawled_iso.clone(),
            crawl_date: crawl_date.to_string(),
            run_id: run_id.to_string(),
            status_validasi: p.series.validation_status.clone(),
            url_sumber: p.source_url.clone(),
            atribut_json,
        });
    }
    Ok(rows)
}

/// Encode rows as ZSTD-compressed Apache Parquet bytes using the exact 18-column schema.
pub fn encode_parquet_zstd(rows: &[RawParquetRow]) -> Result<Vec<u8>, CrawlerError> {
    let schema = raw_zone1_arrow_schema();
    let kunci_seri: Vec<&str> = rows.iter().map(|r| r.kunci_seri.as_str()).collect();
    let sumber: Vec<&str> = rows.iter().map(|r| r.sumber.as_str()).collect();
    let dataset: Vec<&str> = rows.iter().map(|r| r.dataset.as_str()).collect();
    let indikator: Vec<&str> = rows.iter().map(|r| r.indikator.as_str()).collect();
    let komoditas: Vec<Option<&str>> = rows.iter().map(|r| r.komoditas_kode.as_deref()).collect();
    let kabupaten: Vec<Option<&str>> = rows.iter().map(|r| r.kabupaten_kode.as_deref()).collect();
    let satuan: Vec<&str> = rows.iter().map(|r| r.satuan.as_str()).collect();
    let frekuensi: Vec<&str> = rows.iter().map(|r| r.frekuensi.as_str()).collect();
    let periode: Vec<&str> = rows.iter().map(|r| r.periode.as_str()).collect();
    let nilai: Vec<Option<f64>> = rows.iter().map(|r| r.nilai).collect();
    let is_cf: Vec<bool> = rows.iter().map(|r| r.is_carried_forward).collect();
    let jenis_data: Vec<&str> = rows.iter().map(|r| r.jenis_data.as_str()).collect();
    let crawled_at: Vec<&str> = rows.iter().map(|r| r.crawled_at.as_str()).collect();
    let crawl_date: Vec<&str> = rows.iter().map(|r| r.crawl_date.as_str()).collect();
    let run_id: Vec<&str> = rows.iter().map(|r| r.run_id.as_str()).collect();
    let status_val: Vec<&str> = rows.iter().map(|r| r.status_validasi.as_str()).collect();
    let url_sumber: Vec<&str> = rows.iter().map(|r| r.url_sumber.as_str()).collect();
    let atribut_json: Vec<&str> = rows.iter().map(|r| r.atribut_json.as_str()).collect();

    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(StringArray::from(kunci_seri)),
            Arc::new(StringArray::from(sumber)),
            Arc::new(StringArray::from(dataset)),
            Arc::new(StringArray::from(indikator)),
            Arc::new(StringArray::from(komoditas)),
            Arc::new(StringArray::from(kabupaten)),
            Arc::new(StringArray::from(satuan)),
            Arc::new(StringArray::from(frekuensi)),
            Arc::new(StringArray::from(periode)),
            Arc::new(Float64Array::from(nilai)),
            Arc::new(BooleanArray::from(is_cf)),
            Arc::new(StringArray::from(jenis_data)),
            Arc::new(StringArray::from(crawled_at)),
            Arc::new(StringArray::from(crawl_date)),
            Arc::new(StringArray::from(run_id)),
            Arc::new(StringArray::from(status_val)),
            Arc::new(StringArray::from(url_sumber)),
            Arc::new(StringArray::from(atribut_json)),
        ],
    )
    .map_err(|e| CrawlerError::Serialization(format!("gagal membangun RecordBatch: {e}")))?;

    let props = WriterProperties::builder()
        .set_compression(Compression::ZSTD(ZstdLevel::default()))
        .build();
    let mut buf = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut buf, schema, Some(props))
        .map_err(|e| CrawlerError::Serialization(format!("gagal membuat ArrowWriter: {e}")))?;
    writer
        .write(&batch)
        .map_err(|e| CrawlerError::Serialization(format!("gagal menulis batch Parquet: {e}")))?;
    writer
        .close()
        .map_err(|e| CrawlerError::Serialization(format!("gagal menutup ArrowWriter: {e}")))?;
    Ok(buf)
}

/// Decode ZSTD Parquet bytes back into typed `RawParquetRow` entries (validating 18 columns).
pub fn decode_parquet_zstd(raw: Vec<u8>) -> Result<Vec<RawParquetRow>, CrawlerError> {
    let reader = ParquetRecordBatchReaderBuilder::try_new(Bytes::from(raw))
        .map_err(|e| CrawlerError::Serialization(format!("gagal membuka Parquet reader: {e}")))?
        .build()
        .map_err(|e| CrawlerError::Serialization(format!("gagal membangun Parquet reader: {e}")))?;
    let mut out = Vec::new();
    for batch_res in reader {
        let batch = batch_res
            .map_err(|e| CrawlerError::Serialization(format!("gagal baca batch Parquet: {e}")))?;
        if batch.num_columns() != 18 {
            return Err(CrawlerError::SchemaValidation(format!(
                "skema Parquet Zone 1 harus 18 kolom, ditemukan {}",
                batch.num_columns()
            )));
        }
        let col_str = |idx: usize| -> Result<&StringArray, CrawlerError> {
            batch
                .column(idx)
                .as_any()
                .downcast_ref::<StringArray>()
                .ok_or_else(|| CrawlerError::SchemaValidation(format!("kolom {idx} bukan Utf8")))
        };
        let col_f64 = batch
            .column(9)
            .as_any()
            .downcast_ref::<Float64Array>()
            .ok_or_else(|| CrawlerError::SchemaValidation("kolom 9 (nilai) bukan Float64".into()))?;
        let col_cf = batch
            .column(10)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .ok_or_else(|| {
                CrawlerError::SchemaValidation("kolom 10 (is_carried_forward) bukan Boolean".into())
            })?;

        let (c0, c1, c2, c3, c4, c5, c6, c7, c8) = (
            col_str(0)?,
            col_str(1)?,
            col_str(2)?,
            col_str(3)?,
            col_str(4)?,
            col_str(5)?,
            col_str(6)?,
            col_str(7)?,
            col_str(8)?,
        );
        let (c11, c12, c13, c14, c15, c16, c17) = (
            col_str(11)?,
            col_str(12)?,
            col_str(13)?,
            col_str(14)?,
            col_str(15)?,
            col_str(16)?,
            col_str(17)?,
        );

        for row in 0..batch.num_rows() {
            out.push(RawParquetRow {
                kunci_seri: c0.value(row).into(),
                sumber: c1.value(row).into(),
                dataset: c2.value(row).into(),
                indikator: c3.value(row).into(),
                komoditas_kode: (!c4.is_null(row)).then(|| c4.value(row).into()),
                kabupaten_kode: (!c5.is_null(row)).then(|| c5.value(row).into()),
                satuan: c6.value(row).into(),
                frekuensi: c7.value(row).into(),
                periode: c8.value(row).into(),
                nilai: (!col_f64.is_null(row)).then(|| col_f64.value(row)),
                is_carried_forward: col_cf.value(row),
                jenis_data: c11.value(row).into(),
                crawled_at: c12.value(row).into(),
                crawl_date: c13.value(row).into(),
                run_id: c14.value(row).into(),
                status_validasi: c15.value(row).into(),
                url_sumber: c16.value(row).into(),
                atribut_json: c17.value(row).into(),
            });
        }
    }
    Ok(out)
}

/// Per-request values that change even when the upstream data does not.
const VOLATILE_KEYS: &[&str] = &["waktu_crawl", "generationtime_ms"];

/// Strip volatile keys (e.g. `waktu_crawl`) and sort object keys deterministically.
pub fn canonicalize_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                if VOLATILE_KEYS.contains(&k.as_str()) {
                    continue;
                }
                sorted.insert(k.clone(), canonicalize_json(v));
            }
            let out: Map<String, Value> = sorted.into_iter().collect();
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(canonicalize_json).collect()),
        other => other.clone(),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

pub fn compute_payload_sha256(payload: &Value) -> Result<String, CrawlerError> {
    let canonical = canonicalize_json(payload);
    let encoded = serde_json::to_vec(&canonical)
        .map_err(|e| CrawlerError::Serialization(format!("canonical JSON gagal: {e}")))?;
    Ok(sha256_hex(&encoded))
}

/// Hash every upstream response of one dataset run.
///
/// All captures count: hashing only the first one makes a run look unchanged whenever the first
/// region is empty or unchanged, no matter what the other regions returned.
pub fn compute_captures_sha256(captures: &[RawCapture]) -> Result<String, CrawlerError> {
    let mut hasher = Sha256::new();
    for capture in captures {
        // One capture at a time: a large response must not be held in memory three times over.
        let encoded = serde_json::to_vec(&canonicalize_json(&capture.payload))
            .map_err(|e| CrawlerError::Serialization(format!("canonical JSON gagal: {e}")))?;
        hasher.update((encoded.len() as u64).to_le_bytes());
        hasher.update(&encoded);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn compute_params_hash(params: &BTreeMap<String, Value>) -> Result<String, CrawlerError> {
    let encoded = serde_json::to_vec(params)
        .map_err(|e| CrawlerError::Serialization(format!("params JSON gagal: {e}")))?;
    Ok(sha256_hex(&encoded))
}

/// Build the manifest JSON accompanying one ZSTD Parquet write.
#[allow(clippy::too_many_arguments)]
pub fn build_manifest(
    run_id: &str,
    source_code: &str,
    dataset_name: &str,
    crawl_date: &str,
    parquet_key: &str,
    row_count: usize,
    byte_size: usize,
    payload_sha256: &str,
    last_available_date: Option<NaiveDate>,
    written_at: DateTime<Utc>,
) -> RunManifest {
    RunManifest {
        run_id: run_id.to_string(),
        sumber: source_code.trim().to_ascii_uppercase(),
        dataset: dataset_name.trim().to_ascii_lowercase(),
        crawl_date: crawl_date.to_string(),
        parquet_key: parquet_key.to_string(),
        schema_version: SCHEMA_VERSION.to_string(),
        row_count,
        byte_size,
        payload_sha256: payload_sha256.to_string(),
        last_available_date: last_available_date.map(|d| d.format("%Y-%m-%d").to_string()),
        written_at: written_at.to_rfc3339(),
    }
}
