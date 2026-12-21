//! Typed schemas, validation rules (replacing `pandera_schemas.py`), and manifest contracts.

use std::sync::Arc;

use arrow_schema::{DataType, Field, Schema};
use chrono::{DateTime, NaiveDate, Utc};
use ml_domain::enums::SourceStatus;
use ml_domain::errors::DomainError;
use serde::{Deserialize, Serialize};

/// Canonical raw price observation emitted by crawlers into `s3://<bucket>/raw/.../*.parquet`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawPriceRecord {
    pub record_id: String,
    pub sumber: String,
    pub dataset: String,
    pub kunci_seri: String,
    pub indikator: String,
    pub komoditas_kode: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub satuan: String,
    pub frekuensi: String,
    pub periode: NaiveDate,
    pub nilai: Option<f64>,
    pub is_carried_forward: bool,
    pub last_available_date: Option<NaiveDate>,
    pub crawled_at: DateTime<Utc>,
    pub crawl_date: String,
    pub source_status: SourceStatus,
    pub run_id: String,
    pub jenis_data: String,
    pub status_validasi: Option<String>,
}

/// Cleaned Silver price row stored under `silver/silver_prices.parquet`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SilverPriceRow {
    pub kunci_seri: String,
    pub sumber: String,
    pub komoditas_kode: String,
    pub kabupaten_kode: String,
    pub periode: NaiveDate,
    pub nilai: f64,
    pub satuan: String,
    pub weight: f64,
    pub crawled_at: DateTime<Utc>,
}

/// Manifest written alongside each crawler run (`raw/_manifests/run_id=<id>.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlRunManifest {
    pub run_id: String,
    pub sumber: String,
    pub dataset: String,
    pub crawl_date: String,
    pub s3_prefix: String,
    pub row_count: u64,
    pub sha256: String,
    pub schema_version: String,
    pub last_available_date: Option<NaiveDate>,
    pub status: SourceStatus,
}

/// Atomic pointer manifest stored at `models/manifests/active.json` (updated with ETag CAS).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveManifest {
    pub version: String,
    pub cycle_id: String,
    pub updated_at: DateTime<Utc>,
    pub serving_prefix: String,
    pub ledger_key: String,
    pub model_keys: Vec<String>,
    pub artifact_sha256: std::collections::BTreeMap<String, String>,
    pub previous_version: Option<String>,
}

/// Arrow schema for raw/bronze price Parquet files (zstd compressed).
pub fn raw_price_arrow_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("record_id", DataType::Utf8, false),
        Field::new("sumber", DataType::Utf8, false),
        Field::new("dataset", DataType::Utf8, false),
        Field::new("kunci_seri", DataType::Utf8, false),
        Field::new("indikator", DataType::Utf8, false),
        Field::new("komoditas_kode", DataType::Utf8, true),
        Field::new("kabupaten_kode", DataType::Utf8, true),
        Field::new("satuan", DataType::Utf8, false),
        Field::new("frekuensi", DataType::Utf8, false),
        Field::new("periode", DataType::Utf8, false),
        Field::new("nilai", DataType::Float64, true),
        Field::new("is_carried_forward", DataType::Boolean, false),
        Field::new("last_available_date", DataType::Utf8, true),
        Field::new("crawled_at", DataType::Utf8, false),
        Field::new("crawl_date", DataType::Utf8, false),
        Field::new("source_status", DataType::Utf8, false),
        Field::new("run_id", DataType::Utf8, false),
        Field::new("jenis_data", DataType::Utf8, false),
        Field::new("status_validasi", DataType::Utf8, true),
    ]))
}

/// Arrow schema for Silver price Parquet files.
pub fn silver_price_arrow_schema() -> Arc<Schema> {
    Arc::new(Schema::new(vec![
        Field::new("kunci_seri", DataType::Utf8, false),
        Field::new("sumber", DataType::Utf8, false),
        Field::new("komoditas_kode", DataType::Utf8, false),
        Field::new("kabupaten_kode", DataType::Utf8, false),
        Field::new("periode", DataType::Utf8, false),
        Field::new("nilai", DataType::Float64, false),
        Field::new("satuan", DataType::Utf8, false),
        Field::new("weight", DataType::Float64, false),
        Field::new("crawled_at", DataType::Utf8, false),
    ]))
}

/// Report produced by schema validation before Silver/Gold promotion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationReport {
    pub accepted: usize,
    pub rejected: usize,
    pub reasons: Vec<String>,
}

/// Validate a batch of raw price records, returning valid rows and a structured rejection report.
///
/// Mirrors the strict contract checks of `pandera_schemas.py` without failing the entire batch
/// on a single corrupted external row.
pub fn validate_raw_price_batch(rows: &[RawPriceRecord]) -> (Vec<RawPriceRecord>, ValidationReport) {
    let mut valid = Vec::with_capacity(rows.len());
    let mut report = ValidationReport::default();

    for row in rows {
        if row.record_id.trim().is_empty() || row.kunci_seri.trim().is_empty() || row.sumber.trim().is_empty() {
            report.rejected += 1;
            report.reasons.push(format!("kunci kosong pada record '{}'", row.record_id));
            continue;
        }
        if let Some(val) = row.nilai
            && (!val.is_finite() || val <= 0.0)
        {
            report.rejected += 1;
            report
                .reasons
                .push(format!("nilai tidak valid ({val}) pada '{}'", row.record_id));
            continue;
        }
        report.accepted += 1;
        valid.push(row.clone());
    }

    (valid, report)
}

/// Parse a `YYYY-MM-DD` date string strictly into `NaiveDate`.
pub fn parse_iso_date(raw: &str) -> Result<NaiveDate, DomainError> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|e| DomainError::InvalidPayload(format!("tanggal tidak valid '{raw}': {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_row(id: &str, nilai: Option<f64>) -> RawPriceRecord {
        RawPriceRecord {
            record_id: id.into(),
            sumber: "PIHPS".into(),
            dataset: "harga_pangan_harian".into(),
            kunci_seri: "CBM-KRT:1171".into(),
            indikator: "harga".into(),
            komoditas_kode: Some("CBM-KRT".into()),
            kabupaten_kode: Some("1171".into()),
            satuan: "Rp/kg".into(),
            frekuensi: "HARIAN".into(),
            periode: NaiveDate::from_ymd_opt(2026, 6, 30).unwrap(),
            nilai,
            is_carried_forward: false,
            last_available_date: Some(NaiveDate::from_ymd_opt(2026, 6, 30).unwrap()),
            crawled_at: Utc::now(),
            crawl_date: "2026-06-30".into(),
            source_status: SourceStatus::Fresh,
            run_id: "R1".into(),
            jenis_data: "HISTORIS".into(),
            status_validasi: None,
        }
    }

    #[test]
    fn validator_accepts_positive_and_rejects_invalid_values() {
        let rows = vec![
            sample_row("ok-1", Some(42_000.0)),
            sample_row("ok-null-error", None),
            sample_row("bad-neg", Some(-5.0)),
            sample_row("bad-nan", Some(f64::NAN)),
            sample_row("", Some(1000.0)),
        ];
        let (valid, report) = validate_raw_price_batch(&rows);
        assert_eq!(valid.len(), 2);
        assert_eq!(report.accepted, 2);
        assert_eq!(report.rejected, 3);
    }
}
