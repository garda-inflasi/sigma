//! Feature-gated PyTorch GNN placeholder (`#[cfg(feature = "gnn")]`).

use crate::domain::model::MlCoreError;
use crate::domain::ports::QuantileForecaster;

#[derive(Debug, Default, Clone, Copy)]
pub struct GnnForecaster;

impl QuantileForecaster for GnnForecaster {
    fn model_key(&self) -> &'static str {
        "pytorch_gnn"
    }

    fn forecast_quantiles(
        &self,
        _y: &[f64],
        _horizons: &[u32],
    ) -> Result<Vec<[f64; 3]>, MlCoreError> {
        Err(MlCoreError::UnsupportedModelFamily(
            "pytorch_gnn membutuhkan artefak bobot ONNX/Torch eksternal".into(),
        ))
    }
}
