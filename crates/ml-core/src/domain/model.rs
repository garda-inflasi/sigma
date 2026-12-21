//! Model family descriptors & errors.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    Naive,
    SeasonalNaive,
    HoltWinters,
    Sarimax,
    HgbQuantile,
    PytorchGnn,
    Kmeans,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MlCoreError {
    #[error("validasi gagal: {0}")]
    Validation(String),
    #[error("keluarga model tidak didukung pada build ini: {0}")]
    UnsupportedModelFamily(String),
    #[error("tahap pipeline '{stage}' gagal: {reason}")]
    StageFailed { stage: String, reason: String },
    #[error("kesalahan adapter: {0}")]
    Adapter(String),
}
