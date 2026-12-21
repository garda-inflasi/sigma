//! Pure ML integration context for `apps/apiv2` (ZERO MongoDB):
//! hot serving via Redis (`epoch`) + PostgreSQL (`ml_training_cycles`, `crawl_runs`, etc.),
//! cold archive via S3/MinIO Parquet, `X-Garda-Data-Env` demo-data filtering (`saring_demo_data`),
//! and non-breaking `ml` response enrichment.

use chrono::{DateTime, Utc};
use kernel::KernelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DataEnvMode {
    #[default]
    Prod,
    Staging,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MlCycleSummary {
    pub cycle_id: String,
    pub status: String,
    pub s3_serving_prefix: Option<String>,
    pub epoch: u64,
    pub selesai_pada: Option<DateTime<Utc>>,
}

/// Remove rows flagged with demo markers (`is_demo == true` or `data_env == "staging"`/`"demo"`)
/// when serving `prod` mode. Never panics or drops non-demo records.
pub fn saring_demo_data(value: &mut Value, mode: DataEnvMode) {
    if mode != DataEnvMode::Prod {
        return;
    }
    match value {
        Value::Array(items) => {
            items.retain(|item| !is_demo_record(item));
            for item in items.iter_mut() {
                saring_demo_data(item, mode);
            }
        }
        Value::Object(map) => {
            for v in map.values_mut() {
                saring_demo_data(v, mode);
            }
        }
        _ => {}
    }
}

fn is_demo_record(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    if obj.get("is_demo").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    if obj.get("demo").and_then(Value::as_bool) == Some(true) {
        return true;
    }
    obj.get("data_env")
        .and_then(Value::as_str)
        .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "demo" | "staging"))
}

/// Attach optional `ml` enrichment alongside `data` without modifying `data`.
pub fn attach_ml_enrichment(envelope: &mut Value, mode: DataEnvMode, ml_attachment: Option<Value>) {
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

pub trait MlServingRepo: Send + Sync {
    fn list_cycles(&self) -> Result<Vec<MlCycleSummary>, KernelError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn prod_mode_strips_demo_records_and_enriches_without_mutating_data() {
        let mut payload = json!({
            "data": [
                { "id": 1, "nama": "Real", "data_env": "prod" },
                { "id": 2, "nama": "Demo", "is_demo": true },
                { "id": 3, "nama": "Stage", "data_env": "staging" }
            ]
        });
        saring_demo_data(&mut payload, DataEnvMode::Prod);
        let arr = payload["data"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["nama"], "Real");

        attach_ml_enrichment(&mut payload, DataEnvMode::Prod, Some(json!({ "epoch": 7 })));
        assert_eq!(payload["data_env"], "prod");
        assert_eq!(payload["ml"]["epoch"], 7);
        assert_eq!(payload["data"][0]["nama"], "Real");
    }
}
