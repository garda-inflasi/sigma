//! Declarative hyperparameter grids and candidate specs per model family.
//!
//! Mirrors `apps/ml/src/garda_ml/config/model_specs.py`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoostingParams {
    pub n_estimators: u32,
    pub learning_rate: f64,
    pub num_leaves: u32,
    pub min_child_samples: u32,
}

pub const DEFAULT_BOOSTING_PARAMS: BoostingParams = BoostingParams {
    n_estimators: 200,
    learning_rate: 0.04,
    num_leaves: 31,
    min_child_samples: 30,
};

pub const BOOSTING_PARAM_GRID: [BoostingParams; 3] = [
    BoostingParams {
        n_estimators: 120,
        learning_rate: 0.06,
        num_leaves: 15,
        min_child_samples: 40,
    },
    DEFAULT_BOOSTING_PARAMS,
    BoostingParams {
        n_estimators: 300,
        learning_rate: 0.03,
        num_leaves: 63,
        min_child_samples: 20,
    },
];

pub const RIDGE_ALPHAS: [f64; 3] = [0.1, 1.0, 10.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RandomForestParams {
    pub n_estimators: u32,
    pub max_depth: u32,
    pub min_samples_leaf: u32,
}

pub const RF_PARAM_DEFAULTS: RandomForestParams = RandomForestParams {
    n_estimators: 150,
    max_depth: 10,
    min_samples_leaf: 10,
};

pub const KMEANS_CLUSTER_RANGE: [usize; 3] = [2, 3, 4];

pub const DEFAULT_RANDOM_SEED: u64 = 42;
pub const SPATIAL_GRAPH_BANDWIDTH_KM: f64 = 120.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boosting_grid_contains_default_spec() {
        assert_eq!(BOOSTING_PARAM_GRID[1], DEFAULT_BOOSTING_PARAMS);
        assert_eq!(RF_PARAM_DEFAULTS.n_estimators, 150);
        assert_eq!(KMEANS_CLUSTER_RANGE, [2, 3, 4]);
    }
}
