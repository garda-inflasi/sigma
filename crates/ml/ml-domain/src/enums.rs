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
    /// Direct ridge regression on exogenous features blended with Holt-Winters (weights from backtest error).
    RidgeEtsEnsemble,
    /// Native spatial autoregressive lag model with graph attention over neighbouring regencies.
    SpatialSar,
    /// Last price plus half the mean change predicted by the pooled models.
    #[serde(rename = "gabungan_model")]
    Gabungan,
    LogisticRegression,
    RandomForestClassifier,
    Kmeans,
}

impl ModelFamily {
    pub const ALL: [Self; 15] = [
        Self::Naive,
        Self::SeasonalNaive,
        Self::HoltWinters,
        Self::Sarimax,
        Self::RidgeQuantile,
        Self::RandomForestQuantile,
        Self::LightgbmQuantile,
        Self::HgbQuantile,
        Self::PytorchGnn,
        Self::RidgeEtsEnsemble,
        Self::SpatialSar,
        Self::Gabungan,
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
            Self::RidgeEtsEnsemble => "ridge_ets_ensemble",
            Self::SpatialSar => "spatial_sar",
            Self::Gabungan => "gabungan_model",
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
            | Self::PytorchGnn
            | Self::RidgeEtsEnsemble
            | Self::SpatialSar
            | Self::Gabungan => TaskType::Forecasting,
            Self::LogisticRegression | Self::RandomForestClassifier => TaskType::Classification,
            Self::Kmeans => TaskType::Clustering,
        }
    }

    pub const fn is_baseline(self) -> bool {
        matches!(self, Self::Naive | Self::SeasonalNaive)
    }

    /// Indonesian display name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Naive => "Persistensi (naif)",
            Self::SeasonalNaive => "Persistensi musiman pekanan",
            Self::HoltWinters => "Holt-Winters",
            Self::Sarimax => "SARIMAX",
            Self::RidgeQuantile => "Ridge kuantil",
            Self::RandomForestQuantile => "Random forest kuantil",
            Self::LightgbmQuantile => "LightGBM kuantil",
            Self::HgbQuantile => "GBDT kuantil (fitur eksogen)",
            Self::PytorchGnn => "GNN",
            Self::RidgeEtsEnsemble => "Ensembel ridge + Holt-Winters",
            Self::SpatialSar => "Spasial SAR (atensi graf)",
            Self::Gabungan => "Gabungan model (tren, hari besar, cuaca, tetangga)",
            Self::LogisticRegression => "Regresi logistik",
            Self::RandomForestClassifier => "Random forest klasifikasi",
            Self::Kmeans => "K-Means",
        }
    }

    /// Parse a canonical key (`as_str`) back into a family.
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == key)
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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
    /// Own regency food balance (surplus/deficit) and cold-storage stock.
    #[serde(rename = "NERACA")]
    Balance,
    /// Road disruptions in the regency and on its neighbour edges.
    #[serde(rename = "LOGISTIK")]
    Logistics,
    /// Price changes and supply of neighbouring regencies.
    #[serde(rename = "TETANGGA")]
    Neighbours,
    /// Validated field-team prices against the official level.
    #[serde(rename = "LAPANGAN")]
    FieldEntries,
    /// Own price momentum, moving averages and volatility.
    #[serde(rename = "TREN")]
    Trend,
    /// Official BPS macro indicators.
    #[serde(rename = "MAKRO")]
    Macro,
}

impl FactorGroup {
    /// Contract key as written in JSON (`kelompok`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Weather => "CUACA",
            Self::Supply => "PASOKAN",
            Self::ConsumptionIncome => "KONSUMSI_PENDAPATAN",
            Self::Labor => "TENAGA_KERJA",
            Self::EconomicBalance => "NERACA_EKONOMI",
            Self::FieldPriceTrend => "TREN_HARGA_LAPANGAN",
            Self::Calendar => "KALENDER",
            Self::Balance => "NERACA",
            Self::Logistics => "LOGISTIK",
            Self::Neighbours => "TETANGGA",
            Self::FieldEntries => "LAPANGAN",
            Self::Trend => "TREN",
            Self::Macro => "MAKRO",
        }
    }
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
        assert_eq!(ModelFamily::ALL.len(), 15);
        assert_eq!(
            ModelFamily::from_key("spatial_sar"),
            Some(ModelFamily::SpatialSar)
        );
        assert_eq!(ModelFamily::from_key("tidak_ada"), None);
        assert_eq!(
            serde_json::to_string(&FactorGroup::Neighbours).unwrap(),
            "\"TETANGGA\""
        );
        assert_eq!(FactorGroup::Neighbours.as_str(), "TETANGGA");
        let json = serde_json::to_string(&ModelFamily::LightgbmQuantile).unwrap();
        assert_eq!(json, "\"lightgbm_quantile\"");
        let parsed: CycleStatus = serde_json::from_str("\"SEBAGIAN\"").unwrap();
        assert_eq!(parsed, CycleStatus::Partial);
        let sev: SeverityLevel = serde_json::from_str("\"KRITIS\"").unwrap();
        assert_eq!(sev, SeverityLevel::Critical);
    }
}
