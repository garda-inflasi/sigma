//! Stage 4 (`eval`): evaluates forecasts via RMSE/MAPE metrics.

use crate::domain::eval::EvaluationMetrics;
use crate::domain::model::MlCoreError;
use crate::eval::metrics::compute_metrics;

pub fn run(actual: &[f64], predicted: &[f64]) -> Result<EvaluationMetrics, MlCoreError> {
    compute_metrics(actual, predicted)
}
