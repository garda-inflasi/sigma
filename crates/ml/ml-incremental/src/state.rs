//! `O(1)` incremental Holt-Winters / damped state-space updater persisted as `.safetensors`.
//!
//! Zero-copy, pickle-free, safe format stored under `models/state/<model_key>/<cycle_id>/state.safetensors`.

use std::collections::HashMap;

use ml_domain::constants::INFERENCE_SEASON_PERIOD;
use ml_domain::errors::DomainError;
use safetensors::tensor::{Dtype, SafeTensors, TensorView};

/// Compact per-series smoothing state updated in `O(1)` per newly arrived observation.
#[derive(Debug, Clone, PartialEq)]
pub struct IncrementalSmoothingState {
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    pub phi: f64,
    pub level: f64,
    pub trend: f64,
    pub season: [f64; INFERENCE_SEASON_PERIOD],
    pub step_index: u64,
}

impl IncrementalSmoothingState {
    /// Insert ONE newly arrived observation without scanning or retraining historical data.
    pub fn update_one(&mut self, observation: f64) -> Result<(), DomainError> {
        if !observation.is_finite() || observation <= 0.0 {
            return Err(DomainError::InvalidPayload(format!(
                "observasi incremental harus positif dan hingga: {observation}"
            )));
        }
        let m = INFERENCE_SEASON_PERIOD;
        let idx = (self.step_index as usize) % m;
        let s = self.season[idx];
        let err = observation - (self.level + self.phi * self.trend + s);
        self.level = self.level + self.phi * self.trend + self.alpha * err;
        self.trend = self.phi * self.trend + self.alpha * self.beta * err;
        self.season[idx] = s + self.gamma * (1.0 - self.alpha) * err;
        self.step_index += 1;
        Ok(())
    }

    /// Forecast `horizon` steps ahead directly from current in-memory state.
    pub fn forecast(&self, horizon: usize) -> f64 {
        let m = INFERENCE_SEASON_PERIOD;
        let mut damp_sum = 0.0;
        for k in 1..=horizon {
            damp_sum += self.phi.powi(k as i32);
        }
        let s = self.season[(self.step_index as usize + horizon - 1) % m];
        self.level + damp_sum * self.trend + s
    }

    /// Serialize state into `.safetensors` binary format (F64 tensors, safe & zero-copy readable).
    pub fn to_safetensors_bytes(&self) -> Result<Vec<u8>, DomainError> {
        let params = [self.alpha, self.beta, self.gamma, self.phi, self.level, self.trend];
        let params_bytes: Vec<u8> = params.iter().flat_map(|v| v.to_le_bytes()).collect();
        let season_bytes: Vec<u8> = self.season.iter().flat_map(|v| v.to_le_bytes()).collect();
        let step_bytes: [u8; 8] = self.step_index.to_le_bytes();

        let t_params = TensorView::new(Dtype::F64, vec![params.len()], &params_bytes)
            .map_err(|e| DomainError::Storage(format!("tensor params gagal: {e}")))?;
        let t_season = TensorView::new(Dtype::F64, vec![self.season.len()], &season_bytes)
            .map_err(|e| DomainError::Storage(format!("tensor season gagal: {e}")))?;
        let t_step = TensorView::new(Dtype::U64, vec![1], &step_bytes)
            .map_err(|e| DomainError::Storage(format!("tensor step gagal: {e}")))?;

        let mut tensors = HashMap::new();
        tensors.insert("params".to_string(), t_params);
        tensors.insert("season".to_string(), t_season);
        tensors.insert("step".to_string(), t_step);

        safetensors::serialize(&tensors, &None)
            .map_err(|e| DomainError::Storage(format!("gagal serialize state.safetensors: {e}")))
    }

    /// Deserialize state from `.safetensors` bytes.
    pub fn from_safetensors_bytes(bytes: &[u8]) -> Result<Self, DomainError> {
        let st = SafeTensors::deserialize(bytes)
            .map_err(|e| DomainError::ArtifactLoad(format!("gagal deserialize state.safetensors: {e}")))?;

        let p_view = st
            .tensor("params")
            .map_err(|e| DomainError::ArtifactLoad(format!("tensor 'params' tidak ada: {e}")))?;
        let s_view = st
            .tensor("season")
            .map_err(|e| DomainError::ArtifactLoad(format!("tensor 'season' tidak ada: {e}")))?;
        let st_view = st
            .tensor("step")
            .map_err(|e| DomainError::ArtifactLoad(format!("tensor 'step' tidak ada: {e}")))?;

        let p = read_f64_slice(p_view.data(), 6, "params")?;
        let s = read_f64_slice(s_view.data(), INFERENCE_SEASON_PERIOD, "season")?;
        let step_raw = st_view.data();
        if step_raw.len() != 8 {
            return Err(DomainError::ArtifactLoad("tensor 'step' panjang tidak valid".into()));
        }
        let step_index = u64::from_le_bytes(step_raw.try_into().unwrap());

        let mut season = [0.0; INFERENCE_SEASON_PERIOD];
        season.copy_from_slice(&s);

        Ok(Self {
            alpha: p[0],
            beta: p[1],
            gamma: p[2],
            phi: p[3],
            level: p[4],
            trend: p[5],
            season,
            step_index,
        })
    }
}

fn read_f64_slice(raw: &[u8], expected_len: usize, name: &str) -> Result<Vec<f64>, DomainError> {
    if raw.len() != expected_len * 8 {
        return Err(DomainError::ArtifactLoad(format!(
            "tensor '{name}' ukuran salah: got {}, expected {}",
            raw.len(),
            expected_len * 8
        )));
    }
    Ok(raw
        .as_chunks::<8>()
        .0
        .iter()
        .map(|&chunk| f64::from_le_bytes(chunk))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_state_updates_in_o1_and_roundtrips_safetensors() {
        let mut s = IncrementalSmoothingState {
            alpha: 0.5,
            beta: 0.1,
            gamma: 0.2,
            phi: 0.9,
            level: 40_000.0,
            trend: 50.0,
            season: [10.0, -5.0, 0.0, 5.0, -10.0, 15.0, -15.0],
            step_index: 42,
        };
        s.update_one(40_300.0).unwrap();
        assert_eq!(s.step_index, 43);

        let bytes = s.to_safetensors_bytes().expect("serialize");
        let restored = IncrementalSmoothingState::from_safetensors_bytes(&bytes).expect("deserialize");
        assert_eq!(restored, s);
        assert!(restored.forecast(7).is_finite());
    }
}
