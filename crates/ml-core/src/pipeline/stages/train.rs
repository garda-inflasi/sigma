//! Stage 3 (`train`): fits selected forecasters across each series.

use crate::domain::dataset::PriceSeries;
use crate::domain::model::{MlCoreError, ModelFamily};
use crate::models::registry::resolve_forecaster;

pub fn run(series: &[PriceSeries], family: ModelFamily, horizons: &[u32]) -> Result<Vec<Vec<[f64; 3]>>, MlCoreError> {
    let model = resolve_forecaster(family)?;
    series
        .iter()
        .map(|s| model.forecast_quantiles(&s.values, horizons))
        .collect()
}
