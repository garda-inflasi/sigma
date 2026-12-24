//! Immutable domain entities decoupled from PostgreSQL, S3, and HTTP libraries.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::enums::{Frequency, SourceStatus, TriggerType};

/// Declarative dataset metadata targeting a logical Medallion collection name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DatasetDefinition {
    pub name: String,
    pub collection: String,
    pub schedule_tier: String,
    pub stale_sla_days: u32,
    pub default_backfill_days: u32,
}

impl DatasetDefinition {
    pub fn new(
        name: impl Into<String>,
        collection: impl Into<String>,
        schedule_tier: impl Into<String>,
        stale_sla_days: u32,
        default_backfill_days: u32,
    ) -> Self {
        Self {
            name: name.into(),
            collection: collection.into(),
            schedule_tier: schedule_tier.into(),
            stale_sla_days,
            default_backfill_days,
        }
    }
}

/// Logical time-series identifier used for grouping, carry-forward, and storage keys.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeSeriesSpec {
    pub source_code: String,
    pub dataset_name: String,
    pub collection: String,
    pub series_key: String,
    pub indicator: String,
    pub unit: String,
    pub frequency: Frequency,
    pub commodity_code: Option<String>,
    pub regency_code: Option<String>,
    pub source_url: String,
    pub validation_status: String,
}

impl TimeSeriesSpec {
    pub fn document_id(&self, period: NaiveDate, crawl_date: &str) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.source_code,
            self.dataset_name,
            self.series_key,
            period.format("%Y-%m-%d"),
            crawl_date
        )
    }
}

/// Single validated domain observation ready for Zone 1 Parquet persistence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataPoint {
    pub series: TimeSeriesSpec,
    pub period: NaiveDate,
    pub value: Option<f64>,
    pub is_carried_forward: bool,
    pub source_url: String,
    pub attributes: BTreeMap<String, Value>,
}

impl DataPoint {
    pub fn fresh(
        series: TimeSeriesSpec,
        period: NaiveDate,
        value: f64,
        source_url: impl Into<String>,
        attributes: BTreeMap<String, Value>,
    ) -> Self {
        Self {
            series,
            period,
            value: Some(value),
            is_carried_forward: false,
            source_url: source_url.into(),
            attributes,
        }
    }
}

/// Original upstream payload metadata for deterministic SHA-256 deduplication and optional Bronze archival.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawCapture {
    pub source_code: String,
    pub dataset_name: String,
    pub endpoint: String,
    pub params: BTreeMap<String, Value>,
    pub payload: Value,
    pub partition_year: Option<i32>,
    pub capture_date: Option<NaiveDate>,
}

/// Result returned by pure parsers and adapter fetch methods.
#[derive(Debug, Clone, Default)]
pub struct FetchOutcome {
    pub points: Vec<DataPoint>,
    pub raw_captures: Vec<RawCapture>,
    pub rejected_counts: BTreeMap<String, usize>,
    pub warnings: Vec<String>,
    pub failed_series: Vec<TimeSeriesSpec>,
    pub request_count: usize,
    pub failed_count: usize,
    /// Failures among `failed_count` that lie with the source and cost us no data we use. They leave the piece
    /// incomplete, but are a warning rather than an error.
    pub tolerated_count: usize,
    pub skipped_reason: Option<String>,
}

impl FetchOutcome {
    pub fn skipped(reason: impl Into<String>, action: impl Into<String>) -> Self {
        Self {
            skipped_reason: Some(format!(
                "{}{}; tindakan: {}",
                crate::domain::enums::SKIPPED_MESSAGE_PREFIX,
                reason.into(),
                action.into()
            )),
            ..Self::default()
        }
    }

    pub fn reject(&mut self, key: impl Into<String>) {
        *self.rejected_counts.entry(key.into()).or_insert(0) += 1;
    }

    pub fn merge(&mut self, other: Self) {
        self.points.extend(other.points);
        self.raw_captures.extend(other.raw_captures);
        for (k, v) in other.rejected_counts {
            *self.rejected_counts.entry(k).or_insert(0) += v;
        }
        self.warnings.extend(other.warnings);
        self.failed_series.extend(other.failed_series);
        self.request_count += other.request_count;
        self.failed_count += other.failed_count;
        self.tolerated_count += other.tolerated_count;
        if self.skipped_reason.is_none() {
            self.skipped_reason = other.skipped_reason;
        }
    }
}

/// Execution audit summary persisted to `public.crawl_runs` and returned by CLI/control HTTP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_id: String,
    pub source_code: String,
    pub dataset_name: String,
    pub crawl_date: String,
    pub status: SourceStatus,
    pub new_count: usize,
    pub carried_forward_count: usize,
    /// Rows left out because they are already stored (`crawl_runs.jumlah_dilewati_duplikat`).
    #[serde(default)]
    pub duplicate_count: usize,
    pub last_available_date: Option<NaiveDate>,
    pub message: String,
    /// Object key of the Parquet file written by this run (`None` when nothing was stored).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parquet_key: Option<String>,
    /// A forced run stored data identical to what an earlier run already stored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub identical_to_stored: bool,
}

impl RunSummary {
    /// This run stored new observations that downstream training can read. A forced pull of unchanged
    /// data is stored again but gives training nothing new.
    pub fn has_new_data(&self) -> bool {
        self.status == SourceStatus::Fresh
            && self.new_count > 0
            && self.parquet_key.is_some()
            && !self.identical_to_stored
    }
}

/// Metadata row upserted into PostgreSQL `public.crawl_runs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrawlRunRecord {
    pub run_id: String,
    pub crawler: String,
    pub source_code: String,
    pub dataset_name: String,
    pub crawl_date: NaiveDate,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: SourceStatus,
    pub new_count: i32,
    pub carried_forward_count: i32,
    pub last_available_date: Option<NaiveDate>,
    pub s3_prefix: String,
    pub schema_version: String,
    pub payload_sha256: String,
    pub message: String,
    pub trigger: TriggerType,
}

/// Outcome returned after writing one append-only ZSTD Parquet file + manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParquetWriteResult {
    pub run_id: String,
    pub s3_prefix: String,
    pub parquet_key: String,
    pub manifest_key: String,
    pub payload_sha256: String,
    pub row_count: usize,
    pub last_available_date: Option<NaiveDate>,
    pub byte_size: usize,
}

/// Sanitized field entry row read from PostgreSQL `ml.v_raw_harga`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldEntryRow {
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

/// Summary returned by the incremental PostgreSQL field price sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSyncOutcome {
    pub run_id: String,
    pub status: SourceStatus,
    pub written_count: usize,
    pub deleted_count: usize,
    pub rejected_count: usize,
    pub carried_forward_count: usize,
    pub message: String,
}
