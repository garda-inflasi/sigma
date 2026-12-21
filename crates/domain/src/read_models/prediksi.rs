//! Prediction & XAI read model projection + demo-data filter extracted from `ml_enrich.rs` (ADR-08).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataEnvMode {
    #[default]
    Prod,
    Staging,
}

/// Remove rows flagged as demo (`is_demo == true`, `demo == true`, or `data_env` in `demo|staging`)
/// when serving `prod` mode.
pub fn filter_demo_data(value: &mut Value, mode: DataEnvMode) {
    if mode != DataEnvMode::Prod {
        return;
    }
    match value {
        Value::Array(items) => {
            items.retain(|item| !is_demo_record(item));
            for item in items.iter_mut() {
                filter_demo_data(item, mode);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                filter_demo_data(v, mode);
            }
        }
        _ => {}
    }
}

fn is_demo_record(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if obj.get("is_demo").and_then(Value::as_bool) == Some(true)
        || obj.get("demo").and_then(Value::as_bool) == Some(true)
    {
        return true;
    }
    obj.get("data_env")
        .and_then(Value::as_str)
        .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "demo" | "staging"))
}

/// Attach non-breaking `data_env` and optional `ml` metadata alongside `data`.
pub fn attach_ml_metadata(envelope: &mut Value, mode: DataEnvMode, ml_attachment: Option<Value>) {
    let Some(obj) = envelope.as_object_mut() else {
        return;
    };
    let env_label = match mode {
        DataEnvMode::Prod => "prod",
        DataEnvMode::Staging => "staging",
    };
    obj.insert("data_env".into(), Value::String(env_label.into()));
    if let Some(ml) = ml_attachment {
        obj.insert("ml".into(), ml);
    }
}

/// Validated candidate payload persisted to `model_registry` with status `'KANDIDAT'`
/// strictly AFTER `mlv2` (`POST /train`) succeeds outside any DB transaction (Task 13).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelRegistryCandidate {
    pub kode: String,
    pub komoditas_kode: String,
    pub nama: String,
    pub versi: String,
    pub mape: f64,
    pub drift: f64,
    pub algorithm: String,
}

impl ModelRegistryCandidate {
    pub fn build(
        komoditas_kode: &str,
        versi: &str,
        mape: f64,
        drift: f64,
        algorithm: &str,
    ) -> Result<Self, kernel::KernelError> {
        let kom = komoditas_kode.trim();
        let ver = versi.trim();
        if kom.is_empty() {
            return Err(kernel::KernelError::Validation("komoditas_kode wajib diisi".into()));
        }
        if ver.is_empty() {
            return Err(kernel::KernelError::Validation("versi model wajib diisi".into()));
        }
        if !mape.is_finite() || mape < 0.0 {
            return Err(kernel::KernelError::Validation("mape harus >= 0".into()));
        }
        let drift_safe = if drift.is_finite() { drift } else { 0.0 };
        let mut kode = format!("MDL-{kom}-{ver}");
        kode.truncate(64);
        Ok(Self {
            kode,
            komoditas_kode: kom.to_string(),
            nama: format!("Model {kom} ({ver})"),
            versi: ver.chars().take(50).collect(),
            mape,
            drift: drift_safe,
            algorithm: algorithm.trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn prod_mode_filters_demo_records_and_preserves_real() {
        let mut payload = json!({
            "data": [
                { "id": 1, "data_env": "prod" },
                { "id": 2, "is_demo": true },
                { "id": 3, "data_env": "staging" }
            ]
        });
        filter_demo_data(&mut payload, DataEnvMode::Prod);
        let arr = payload["data"].as_array();
        assert_eq!(arr.map(Vec::len), Some(1));
        assert_eq!(payload["data"][0]["id"], 1);
        attach_ml_metadata(&mut payload, DataEnvMode::Prod, Some(json!({ "engine": "mlv2-rust" })));
        assert_eq!(payload["data_env"], "prod");
        assert_eq!(payload["ml"]["engine"], "mlv2-rust");
    }
}
