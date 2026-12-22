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

/// Remove demo data when serving `prod` mode: rows flagged as demo (`is_demo`, `demo`, `data_env` in
/// `demo|staging`) or produced by a `DEMO` source disappear from lists, and such blocks inside an object become
/// `null`, which the web shows as "not available".
pub fn filter_demo_data(value: &mut Value, mode: DataEnvMode) {
    if mode != DataEnvMode::Prod {
        return;
    }
    match value {
        Value::Array(items) => {
            items.retain(|item| !is_demo_record(item) && !is_demo_source(item));
            for item in items.iter_mut() {
                filter_demo_data(item, mode);
            }
        }
        Value::Object(map) => {
            if map.get("demo") == Some(&Value::Bool(true)) {
                map.insert("demo".into(), Value::Bool(false));
                // A pipeline summary keeps its shape, but its counts and quality scores were computed from demo rows.
                if map.contains_key("bronze") {
                    for tahap in ["bronze", "silver", "gold"] {
                        map.insert(tahap.into(), 0.into());
                    }
                    if let Some(mutu) = map.get_mut("mutu").and_then(Value::as_object_mut) {
                        mutu.values_mut().for_each(|v| *v = Value::Null);
                    }
                }
            }
            for v in map.values_mut() {
                if is_demo_source(v) {
                    *v = Value::Null;
                } else {
                    filter_demo_data(v, mode);
                }
            }
        }
        _ => {}
    }
}

/// Whether an object names a demo source, whatever the letter case.
fn is_demo_source(v: &Value) -> bool {
    ["sumber", "sumber_model", "sumber_narasi", "pemicu"]
        .iter()
        .any(|k| v.get(k).and_then(Value::as_str).is_some_and(|s| s.trim().eq_ignore_ascii_case("DEMO")))
        || bukti_dari_demo(v)
}

/// Whether an ML explanation card rests on seed rows: one of its `sumber_bukti` is `<tabel>:DEMO`, or its
/// `bukti.sumber_neraca` is `DEMO`. Cycles run before ML ignored seed balances still carry such cards.
pub fn bukti_dari_demo(v: &Value) -> bool {
    let demo = |s: &str| s.trim().eq_ignore_ascii_case("DEMO");
    let dari_sumber = v
        .get("sumber_bukti")
        .and_then(Value::as_array)
        .is_some_and(|daftar| {
            daftar
                .iter()
                .filter_map(Value::as_str)
                .any(|s| s.rsplit_once(':').is_some_and(|(_, asal)| demo(asal)))
        });
    dari_sumber
        || v.get("bukti")
            .and_then(|b| b.get("sumber_neraca"))
            .and_then(Value::as_str)
            .is_some_and(demo)
}

fn is_demo_record(v: &Value) -> bool {
    let Some(obj) = v.as_object() else {
        return false;
    };
    // Summaries with real blocks beside the demo ones are cleaned block by block instead of dropped.
    let ringkasan = obj.contains_key("inflasi") || obj.contains_key("bronze");
    if obj.get("is_demo").and_then(Value::as_bool) == Some(true)
        || (obj.get("demo").and_then(Value::as_bool) == Some(true) && !ringkasan)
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

    #[test]
    fn prod_mode_blanks_demo_blocks_and_keeps_the_rest() {
        let asli = json!({
            "demo": true,
            "inflasi": { "sumber": "demo ", "yoy": 3.1 },
            "neraca": { "sumber": "BPS", "ketersediaan": 10 },
            "model": [{ "id": "1", "sumber": "DEMO" }, { "id": "2", "sumber": "MODEL" }],
            "pipeline": { "demo": true, "bronze": 5, "silver": 4, "gold": 3, "mutu": { "lengkap": 98 } },
        });
        let mut v = asli.clone();
        filter_demo_data(&mut v, DataEnvMode::Prod);
        assert_eq!(
            v,
            json!({
                "demo": false,
                "inflasi": null,
                "neraca": { "sumber": "BPS", "ketersediaan": 10 },
                "model": [{ "id": "2", "sumber": "MODEL" }],
                "pipeline": { "demo": false, "bronze": 0, "silver": 0, "gold": 0, "mutu": { "lengkap": null } },
            })
        );
        let mut staging = asli.clone();
        filter_demo_data(&mut staging, DataEnvMode::Staging);
        assert_eq!(staging, asli);
    }

    #[test]
    fn prod_mode_drops_ml_cards_resting_on_demo_balances() {
        let asli = json!({
            "kartu_kendala": [
                { "kelompok": "NERACA", "sumber_bukti": ["neraca_wilayah", "neraca_wilayah:DEMO"] },
                { "kelompok": "NERACA", "sumber_bukti": ["neraca_wilayah"], "bukti": { "sumber_neraca": "demo" } },
                { "kelompok": "NERACA", "sumber_bukti": ["neraca_wilayah", "neraca_wilayah:BAPANAS"] },
                { "kelompok": "CUACA", "sumber_bukti": ["OPEN_METEO"] }
            ]
        });
        let mut v = asli.clone();
        filter_demo_data(&mut v, DataEnvMode::Prod);
        let kelompok: Vec<_> = v["kartu_kendala"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|k| k["sumber_bukti"][1].clone())
            .collect();
        assert_eq!(kelompok, [json!("neraca_wilayah:BAPANAS"), Value::Null]);
        let mut staging = asli.clone();
        filter_demo_data(&mut staging, DataEnvMode::Staging);
        assert_eq!(staging, asli);
    }
}
