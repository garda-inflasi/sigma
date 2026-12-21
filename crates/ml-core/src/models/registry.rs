//! Model registry resolver enforcing explicit `UnsupportedModelFamily` when `gnn` feature is off.

use crate::domain::model::{MlCoreError, ModelFamily};
use crate::domain::ports::QuantileForecaster;

use super::holt_winters::HoltWintersForecaster;
use super::naive::NaiveForecaster;

pub fn resolve_forecaster(family: ModelFamily) -> Result<Box<dyn QuantileForecaster>, MlCoreError> {
    match family {
        ModelFamily::Naive | ModelFamily::SeasonalNaive => Ok(Box::new(NaiveForecaster)),
        ModelFamily::HoltWinters | ModelFamily::Sarimax | ModelFamily::HgbQuantile => {
            Ok(Box::new(HoltWintersForecaster::default()))
        }
        ModelFamily::PytorchGnn => {
            #[cfg(feature = "gnn")]
            {
                Ok(Box::new(super::gnn::GnnForecaster))
            }
            #[cfg(not(feature = "gnn"))]
            {
                Err(MlCoreError::UnsupportedModelFamily(
                    "ModelFamily::PytorchGnn memerlukan feature flag 'gnn'".into(),
                ))
            }
        }
        ModelFamily::Kmeans => Err(MlCoreError::UnsupportedModelFamily(
            "Kmeans adalah RegionClusterer, bukan QuantileForecaster".into(),
        )),
    }
}
