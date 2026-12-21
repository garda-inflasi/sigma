//! Single source of truth for all 8 consolidated active ML ports (`#22`).
//! Replaces duplicate `AsyncObjectStore` & `AsyncLockManager` from legacy `ml-data`.

use chrono::NaiveDate;
use kernel::LockKey;

use super::cycle::CycleContext;
use super::dataset::{MedallionCounts, PriceSeries};
use super::explain::XaiSummary;
use super::model::MlCoreError;

pub trait QuantileForecaster: Send + Sync {
    fn model_key(&self) -> &'static str;
    fn forecast_quantiles(&self, y: &[f64], horizons: &[u32]) -> Result<Vec<[f64; 3]>, MlCoreError>;
}

pub trait RiskClassifier: Send + Sync {
    fn model_key(&self) -> &'static str;
    fn predict_proba(&self, features: &[Vec<f64>]) -> Result<Vec<f64>, MlCoreError>;
}

pub trait RegionClusterer: Send + Sync {
    fn fit_predict(
        &self,
        regency_codes: &[String],
        matrix: &[Vec<f64>],
    ) -> Result<Vec<(String, u32)>, MlCoreError>;
}

pub trait FeatureExplainer: Send + Sync {
    fn explain(
        &self,
        commodity_code: &str,
        regency_code: &str,
        feature_names: &[String],
        values: &[Option<f64>],
    ) -> Result<XaiSummary, MlCoreError>;
}

pub trait RawDatasetReader: Send + Sync {
    fn read_since(&self, watermark: Option<NaiveDate>) -> Result<Vec<PriceSeries>, MlCoreError>;
}

pub trait ServingWriter: Send + Sync {
    fn commit_cycle(
        &self,
        ctx: &CycleContext,
        counts: &MedallionCounts,
        xai: &[XaiSummary],
    ) -> Result<(), MlCoreError>;
}

pub trait LockManager: Send + Sync {
    fn try_acquire(&self, key: LockKey) -> Result<bool, MlCoreError>;
    fn release(&self, key: LockKey) -> Result<(), MlCoreError>;
}

pub trait ArtifactStore: Send + Sync {
    fn put_bytes(&self, key: &str, data: &[u8]) -> Result<String, MlCoreError>;
    fn get_bytes(&self, key: &str) -> Result<Vec<u8>, MlCoreError>;
}
