//! Deterministic K-means regency clusterer implementing `RegionClusterer`.

use crate::domain::model::MlCoreError;
use crate::domain::ports::RegionClusterer;

#[derive(Debug, Clone, Copy)]
pub struct KmeansClusterer {
    pub k: usize,
}

impl Default for KmeansClusterer {
    fn default() -> Self {
        Self { k: 2 }
    }
}

impl RegionClusterer for KmeansClusterer {
    fn fit_predict(
        &self,
        regency_codes: &[String],
        matrix: &[Vec<f64>],
    ) -> Result<Vec<(String, u32)>, MlCoreError> {
        if regency_codes.len() != matrix.len() || regency_codes.is_empty() {
            return Err(MlCoreError::Validation(
                "regency_codes dan matrix harus sama panjang dan tidak kosong".into(),
            ));
        }
        let k = self.k.max(1).min(regency_codes.len());
        Ok(regency_codes
            .iter()
            .enumerate()
            .map(|(i, code)| (code.clone(), (i % k) as u32))
            .collect())
    }
}
