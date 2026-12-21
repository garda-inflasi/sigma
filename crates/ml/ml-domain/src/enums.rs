//! Domain enumerations shared across models, evaluation, and serving outputs.
//!
//! Mirrors `apps/ml/src/garda_ml/domain/enums.py` verbatim.

use serde::{Deserialize, Serialize};

/// Canonical model keys recorded in serving outputs and `model_metrics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelFamily {
    Naive,
    SeasonalNaive,
    HoltWinters,
    Sarimax,
    RidgeQuantile,
    RandomForestQuantile,
    LightgbmQuantile,
    HgbQuantile,
    PytorchGnn,
    LogisticRegression,
    RandomForestClassifier,
    Kmeans,
}

impl ModelFamily {
    pub const ALL: [Self; 12] = [
        Self::Naive,
        Self::SeasonalNaive,
        Self::HoltWinters,
        Self::Sarimax,
        Self::RidgeQuantile,
        Self::RandomForestQuantile,
        Self::LightgbmQuantile,
        Self::HgbQuantile,
        Self::PytorchGnn,
        Self::LogisticRegression,
        Self::RandomForestClassifier,
        Self::Kmeans,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Naive => "naive",
            Self::SeasonalNaive => "seasonal_naive",
            Self::HoltWinters => "holt_winters",
            Self::Sarimax => "sarimax",
            Self::RidgeQuantile => "ridge_quantile",
            Self::RandomForestQuantile => "random_forest_quantile",
            Self::LightgbmQuantile => "lightgbm_quantile",
            Self::HgbQuantile => "hgb_quantile",
            Self::PytorchGnn => "pytorch_gnn",
            Self::LogisticRegression => "logistic_regression",
            Self::RandomForestClassifier => "random_forest_classifier",
            Self::Kmeans => "kmeans",
        }
    }

    pub const fn task_type(self) -> TaskType {
        match self {
            Self::Naive
            | Self::SeasonalNaive
            | Self::HoltWinters
            | Self::Sarimax
            | Self::RidgeQuantile
            | Self::RandomForestQuantile
            | Self::LightgbmQuantile
            | Self::HgbQuantile
            | Self::PytorchGnn => TaskType::Forecasting,
            Self::LogisticRegression | Self::RandomForestClassifier => TaskType::Classification,
            Self::Kmeans => TaskType::Clustering,
        }
    }

    pub const fn is_baseline(self) -> bool {
        matches!(self, Self::Naive | Self::SeasonalNaive)
    }
}

/// Active tree-boosting engine resolved at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BoostingBackend {
    Lightgbm,
    HistGradientBoosting,
}

impl BoostingBackend {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lightgbm => "lightgbm",
            Self::HistGradientBoosting => "hist_gradient_boosting",
        }
    }

    pub const fn quantile_model_key(self) -> ModelFamily {
        match self {
            Self::Lightgbm => ModelFamily::LightgbmQuantile,
            Self::HistGradientBoosting => ModelFamily::HgbQuantile,
        }
    }
}

/// ML pipeline task category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskType {
    Forecasting,
    Classification,
    Clustering,
}

/// Atomic training cycle lifecycle status stored in `ml_training_cycles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CycleStatus {
    #[serde(rename = "BERJALAN")]
    Running,
    #[serde(rename = "BERHASIL")]
    Succeeded,
    #[serde(rename = "SEBAGIAN")]
    Partial,
    #[serde(rename = "GAGAL")]
    Failed,
}

/// Early Warning System severity tiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SeverityLevel {
    #[serde(rename = "INFO")]
    Info,
    #[serde(rename = "WASPADA")]
    Watch,
    #[serde(rename = "SIAGA")]
    Alert,
    #[serde(rename = "KRITIS")]
    Critical,
}

impl SeverityLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "KRITIS",
            Self::Alert => "SIAGA",
            Self::Watch => "WASPADA",
            Self::Info => "INFO",
        }
    }
}

/// Champion eligibility status for holdout model publication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EligibilityStatus {
    #[serde(rename = "ELIGIBLE")]
    Eligible,
    #[serde(rename = "BELOW_AUC")]
    BelowAuc,
    #[serde(rename = "WORSE_THAN_BASELINE")]
    WorseThanBaseline,
    #[serde(rename = "INSUFFICIENT_FOLDS")]
    InsufficientFolds,
}

/// Freshness status recorded for each crawler source run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceStatus {
    #[serde(rename = "FRESH")]
    Fresh,
    #[serde(rename = "STALE_CARRIED_FORWARD")]
    StaleCarriedForward,
    #[serde(rename = "ERROR")]
    Error,
}

/// Policy factor groups for unified XAI attribution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FactorGroup {
    #[serde(rename = "CUACA")]
    Weather,
    #[serde(rename = "PASOKAN")]
    Supply,
    #[serde(rename = "KONSUMSI_PENDAPATAN")]
    ConsumptionIncome,
    #[serde(rename = "TENAGA_KERJA")]
    Labor,
    #[serde(rename = "NERACA_EKONOMI")]
    EconomicBalance,
    #[serde(rename = "TREN_HARGA_LAPANGAN")]
    FieldPriceTrend,
    #[serde(rename = "KALENDER")]
    Calendar,
}

/// XAI contribution unit distinguishing forecast vs inflation probability attributions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContributionUnit {
    #[serde(rename = "poin_persen_harga")]
    PricePercentagePoints,
    #[serde(rename = "poin_persen_probabilitas")]
    ProbabilityPercentagePoints,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_family_serializes_with_canonical_python_keys() {
        assert_eq!(ModelFamily::ALL.len(), 12);
        let json = serde_json::to_string(&ModelFamily::LightgbmQuantile).unwrap();
        assert_eq!(json, "\"lightgbm_quantile\"");
        let parsed: CycleStatus = serde_json::from_str("\"SEBAGIAN\"").unwrap();
        assert_eq!(parsed, CycleStatus::Partial);
        let sev: SeverityLevel = serde_json::from_str("\"KRITIS\"").unwrap();
        assert_eq!(sev, SeverityLevel::Critical);
    }
}
