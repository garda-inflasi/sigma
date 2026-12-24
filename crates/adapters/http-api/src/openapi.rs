//! Generate `openapi/apiv2.json` for `http-api` routes.

use http_core::AuthMode;
use serde_json::{Map, Value, json};

use crate::auth::AUTH_ROUTE_SPECS;
use crate::cold_storage::COLD_STORAGE_ROUTE_SPECS;
use crate::crawler_dataset::CRAWLER_DATASET_ROUTE_SPECS;
use crate::dashboard::DASHBOARD_ROUTE_SPECS;
use crate::eksekutif::EKSEKUTIF_ROUTE_SPECS;
use crate::ews::EWS_ROUTE_SPECS;
use crate::harga::HARGA_ROUTE_SPECS;
use crate::hnt::HNT_ROUTE_SPECS;
use crate::inflasi::INFLASI_ROUTE_SPECS;
use crate::impersonation::IMPERSONATION_ROUTE_SPECS;
use crate::impor_data::IMPOR_DATA_ROUTE_SPECS;
use crate::indikator::INDIKATOR_ROUTE_SPECS;
use crate::intervensi::INTERVENSI_ROUTE_SPECS;
use crate::kalender::KALENDER_ROUTE_SPECS;
use crate::kpi::KPI_ROUTE_SPECS;
use crate::lapangan::LAPANGAN_ROUTE_SPECS;
use crate::master::MASTER_ROUTE_SPECS;
use crate::ml::ML_ROUTE_SPECS;
use crate::policy_brief::POLICY_BRIEF_ROUTE_SPECS;
use crate::prediksi::PREDIKSI_ROUTE_SPECS;
use crate::profile::PROFILE_ROUTE_SPECS;
use crate::siklus::SIKLUS_ROUTE_SPECS;
use crate::spasial::SPASIAL_ROUTE_SPECS;
use crate::sumber_data::SUMBER_DATA_ROUTE_SPECS;

fn insert_perm_routes(
    paths: &mut Map<String, Value>,
    specs: &[(http::Method, &str, &str, usize, u64, &str)],
) {
    for (method, path, perm, body_limit, timeout, summary) in specs {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        op.insert("x-permission".into(), Value::String((*perm).to_string()));
        op.insert("x-body-limit-bytes".into(), Value::Number((*body_limit).into()));
        op.insert("x-timeout-secs".into(), Value::Number((*timeout).into()));
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        op.insert(
            "responses".into(),
            json!({
                "200": { "description": "OK" },
                "401": { "description": "Unauthorized" },
                "403": { "description": "Forbidden" },
                "413": { "description": "Payload Too Large" },
                "503": { "description": "Adapter pending wiring" }
            }),
        );
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }
}

pub fn build_api_openapi() -> Value {
    let mut paths = Map::new();
    for (method, path, auth_mode, _, summary) in AUTH_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        if matches!(auth_mode, AuthMode::Bearer | AuthMode::MfaChallenge) {
            op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        }
        op.insert(
            "responses".into(),
            json!({
                "200": { "description": "OK" },
                "401": { "description": "Unauthorized" },
                "429": { "description": "Rate Limited" },
                "503": { "description": "Adapter pending wiring" }
            }),
        );
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    insert_perm_routes(&mut paths, MASTER_ROUTE_SPECS);
    insert_perm_routes(&mut paths, SUMBER_DATA_ROUTE_SPECS);
    insert_perm_routes(&mut paths, CRAWLER_DATASET_ROUTE_SPECS);
    insert_perm_routes(&mut paths, IMPOR_DATA_ROUTE_SPECS);
    insert_perm_routes(&mut paths, KALENDER_ROUTE_SPECS);
    insert_perm_routes(&mut paths, INDIKATOR_ROUTE_SPECS);
    insert_perm_routes(&mut paths, HNT_ROUTE_SPECS);
    insert_perm_routes(&mut paths, INFLASI_ROUTE_SPECS);
    insert_perm_routes(&mut paths, HARGA_ROUTE_SPECS);
    insert_perm_routes(&mut paths, LAPANGAN_ROUTE_SPECS);
    insert_perm_routes(&mut paths, EKSEKUTIF_ROUTE_SPECS);
    insert_perm_routes(&mut paths, PREDIKSI_ROUTE_SPECS);
    insert_perm_routes(&mut paths, SPASIAL_ROUTE_SPECS);
    insert_perm_routes(&mut paths, COLD_STORAGE_ROUTE_SPECS);
    insert_perm_routes(&mut paths, INTERVENSI_ROUTE_SPECS);
    insert_perm_routes(&mut paths, POLICY_BRIEF_ROUTE_SPECS);
    insert_perm_routes(&mut paths, KPI_ROUTE_SPECS);
    insert_perm_routes(&mut paths, SIKLUS_ROUTE_SPECS);

    for (method, path, summary) in PROFILE_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    for (method, path, perm, summary) in IMPERSONATION_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        if let Some(p) = perm {
            op.insert("x-permission".into(), Value::String((*p).to_string()));
        }
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    for (method, path, perm, _, _, is_streaming, summary) in ML_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        op.insert("x-permission".into(), Value::String((*perm).to_string()));
        if *is_streaming {
            op.insert("x-streaming".into(), Value::Bool(true));
        }
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    for (method, path, perm, secondary, summary) in DASHBOARD_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        op.insert("x-permission".into(), Value::String((*perm).to_string()));
        if let Some(sec) = secondary {
            op.insert("x-secondary-permission".into(), Value::String((*sec).to_string()));
        }
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    for (method, path, perm, _, _, is_streaming, summary) in EWS_ROUTE_SPECS {
        let entry = paths
            .entry((*path).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let mut op = Map::new();
        op.insert("summary".into(), Value::String((*summary).to_string()));
        op.insert("x-permission".into(), Value::String((*perm).to_string()));
        if *is_streaming {
            op.insert("x-streaming".into(), Value::Bool(true));
        }
        op.insert("security".into(), json!([{ "BearerAuth": [] }]));
        entry
            .as_object_mut()
            .expect("path item object")
            .insert(method.as_str().to_ascii_lowercase(), Value::Object(op));
    }

    paths.insert(
        "/.well-known/jwks.json".into(),
        json!({
            "get": {
                "summary": "Public JWKS (user signing keys only)",
                "responses": { "200": { "description": "JWKS document" } }
            }
        }),
    );

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Garda Inflasi Public API v2 (http-api)",
            "version": "0.2.0"
        },
        "components": {
            "securitySchemes": {
                "BearerAuth": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" }
            }
        },
        "paths": Value::Object(paths)
    })
}
