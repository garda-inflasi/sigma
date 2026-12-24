//! Runtime backend resolver & canonical 15-family model registry.
//!
//! Mirrors `apps/ml/src/garda_ml/models/{registry,backend_resolver}.py`.

use ml_domain::constants::{
    FORECAST_MIN_POINTS, GLOBAL_MIN_POINTS, GNN_MIN_POINTS, HOLT_WINTERS_MIN_POINTS, SARIMAX_MIN_POINTS,
};
use ml_domain::enums::{BoostingBackend, ModelFamily, TaskType};

/// Active tree-boosting backend chosen at runtime with fallback transparency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedBackend {
    pub backend: BoostingBackend,
    pub quantile_model_key: ModelFamily,
    pub is_fallback: bool,
    pub reason: String,
}

/// Resolve tree-boosting backend; falls back transparently to pure-Rust histogram GBDT.
pub fn resolve_boosting_backend(force_hgb_fallback: bool) -> ResolvedBackend {
    if force_hgb_fallback || !cfg!(feature = "lightgbm") {
        let reason = if force_hgb_fallback {
            "force_hgb_fallback aktif".into()
        } else {
            "fitur native lightgbm tidak dikompilasi; memakai fallback hgb_quantile".into()
        };
        return ResolvedBackend {
            backend: BoostingBackend::HistGradientBoosting,
            quantile_model_key: ModelFamily::HgbQuantile,
            is_fallback: true,
            reason,
        };
    }

    ResolvedBackend {
        backend: BoostingBackend::Lightgbm,
        quantile_model_key: ModelFamily::LightgbmQuantile,
        is_fallback: false,
        reason: "lightgbm aktif".into(),
    }
}

/// Static registration descriptor for one canonical [`ModelFamily`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelRegistration {
    pub family: ModelFamily,
    pub task_type: TaskType,
    pub min_observations: usize,
    pub requires_optional_feature: Option<&'static str>,
}

/// Return registrations for all 15 canonical model families.
pub fn all_registrations() -> [ModelRegistration; 15] {
    [
        ModelRegistration {
            family: ModelFamily::Naive,
            task_type: TaskType::Forecasting,
            min_observations: FORECAST_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::SeasonalNaive,
            task_type: TaskType::Forecasting,
            min_observations: FORECAST_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::HoltWinters,
            task_type: TaskType::Forecasting,
            min_observations: HOLT_WINTERS_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::Sarimax,
            task_type: TaskType::Forecasting,
            min_observations: SARIMAX_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::RidgeQuantile,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::RandomForestQuantile,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::LightgbmQuantile,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: Some("lightgbm"),
        },
        ModelRegistration {
            family: ModelFamily::HgbQuantile,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::PytorchGnn,
            task_type: TaskType::Forecasting,
            min_observations: GNN_MIN_POINTS,
            requires_optional_feature: Some("deep"),
        },
        ModelRegistration {
            family: ModelFamily::RidgeEtsEnsemble,
            task_type: TaskType::Forecasting,
            // Pooled training rows of the ridge part; the Holt-Winters part needs its own minimum.
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::SpatialSar,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::Gabungan,
            task_type: TaskType::Forecasting,
            min_observations: GLOBAL_MIN_POINTS,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::LogisticRegression,
            task_type: TaskType::Classification,
            min_observations: 12,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::RandomForestClassifier,
            task_type: TaskType::Classification,
            min_observations: 30,
            requires_optional_feature: None,
        },
        ModelRegistration {
            family: ModelFamily::Kmeans,
            task_type: TaskType::Clustering,
            min_observations: 4,
            requires_optional_feature: None,
        },
    ]
}

/// Registration of one family.
pub fn registration(family: ModelFamily) -> Option<ModelRegistration> {
    all_registrations().into_iter().find(|r| r.family == family)
}

/// Return eligible statistical forecasting families given valid observation count.
pub fn statistical_candidates(valid_point_count: usize) -> Vec<ModelFamily> {
    if valid_point_count < HOLT_WINTERS_MIN_POINTS {
        return vec![ModelFamily::Naive, ModelFamily::SeasonalNaive];
    }
    if valid_point_count < SARIMAX_MIN_POINTS {
        return vec![
            ModelFamily::Naive,
            ModelFamily::SeasonalNaive,
            ModelFamily::HoltWinters,
        ];
    }
    vec![
        ModelFamily::Naive,
        ModelFamily::SeasonalNaive,
        ModelFamily::HoltWinters,
        ModelFamily::Sarimax,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_covers_all_fourteen_families_and_tier_thresholds() {
        let regs = all_registrations();
        assert_eq!(regs.len(), 15);
        for family in ModelFamily::ALL {
            assert_eq!(registration(family).map(|r| r.family), Some(family));
        }
        assert_eq!(
            statistical_candidates(16),
            vec![ModelFamily::Naive, ModelFamily::SeasonalNaive]
        );
        assert_eq!(statistical_candidates(45).len(), 3);
        assert_eq!(statistical_candidates(120).len(), 4);

        let fallback = resolve_boosting_backend(true);
        assert!(fallback.is_fallback);
        assert_eq!(fallback.quantile_model_key, ModelFamily::HgbQuantile);
    }
}
