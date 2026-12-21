//! Pure port traits for pluggable estimators, explainers, and infrastructure adapters.
//!
//! No async runtime or driver crate is required in `ml-domain`.

use chrono::NaiveDate;

use crate::entities::{CrawlRunMetadata, CycleOutputs, PriceSeries, RegionCluster, XaiExplanation};
use crate::errors::DomainError;

/// Capability trait for quantile price forecasting estimators.
pub trait QuantileForecaster: Send + Sync {
    fn model_key(&self) -> &'static str;
    fn forecast_quantiles(&self, log_y: &[f64], horizons: &[u32]) -> Result<Vec<[f64; 3]>, DomainError>;
}

/// Capability trait for calibrated binary risk classifiers.
pub trait RiskClassifier: Send + Sync {
    fn model_key(&self) -> &'static str;
    fn predict_proba(&self, features: &[Vec<f64>]) -> Result<Vec<f64>, DomainError>;
}

/// Capability trait for unsupervised regency clustering models.
pub trait RegionClusterer: Send + Sync {
    fn fit_predict(&self, regency_codes: &[String], matrix: &[Vec<f64>]) -> Result<Vec<RegionCluster>, DomainError>;
}

/// Capability trait for model-specific feature attribution strategies.
pub trait FeatureExplainer: Send + Sync {
    fn explain(
        &self,
        target: &str,
        commodity_code: Option<&str>,
        regency_code: &str,
        feature_names: &[String],
        values: &[f64],
    ) -> Result<XaiExplanation, DomainError>;
}

/// Outbound port for reading raw crawler Parquet partitions + field entries after a watermark.
pub trait RawDatasetReader: Send + Sync {
    fn read_since(&self, watermark: Option<NaiveDate>) -> Result<(Vec<PriceSeries>, Vec<CrawlRunMetadata>), DomainError>;
}

/// Outbound port for atomic 3-step serving persistence (S3 Parquet archive + PG tx + Redis epoch/SSE).
pub trait ServingWriter: Send + Sync {
    fn write_cycle_outputs(&self, outputs: &CycleOutputs) -> Result<(), DomainError>;
}

/// Outbound port for distributed worker lease lock (`ml_worker_locks` + PG advisory lock).
pub trait LockManager: Send + Sync {
    fn try_acquire(&self, lock_name: &str, ttl_secs: u64) -> Result<Option<u64>, DomainError>;
    fn assert_held(&self, lock_name: &str, fencing_token: u64) -> Result<(), DomainError>;
    fn release(&self, lock_name: &str, fencing_token: u64) -> Result<(), DomainError>;
}

/// Outbound port for versioned model/state/memory artifacts in S3/MinIO (`.safetensors`, `.parquet`, `.usearch`).
pub trait ArtifactStore: Send + Sync {
    fn put_bytes(&self, key: &str, bytes: &[u8]) -> Result<String, DomainError>;
    fn get_bytes(&self, key: &str) -> Result<Vec<u8>, DomainError>;
}
