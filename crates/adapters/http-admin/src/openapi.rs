//! Generate `openapi/admin.json` directly from `RouteSpec` with automatic `x-permission`
//! and security annotations (`ClientKey`, `StaffBearer`).

use serde_json::{Map, Value, json};

use crate::all_route_specs;
use crate::registry::Access;

pub fn build_admin_openapi() -> Value {
    let mut paths = Map::new();
    for spec in all_route_specs() {
        let entry = paths
            .entry(spec.path.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        let method_key = spec.method.as_str().to_ascii_lowercase();
        let mut op = Map::new();
        op.insert("summary".into(), Value::String(spec.summary.to_string()));
        op.insert(
            "x-body-limit-bytes".into(),
            Value::Number(spec.body_limit_bytes.into()),
        );
        op.insert(
            "x-timeout-secs".into(),
            Value::Number(spec.timeout_secs.into()),
        );
        match spec.access {
            Access::Permission(code) => {
                op.insert("x-permission".into(), Value::String(code.to_string()));
                op.insert(
                    "security".into(),
                    json!([{ "ClientKey": [], "StaffBearer": [] }]),
                );
            }
            Access::Role(role) => {
                op.insert("x-role".into(), Value::String(role.to_string()));
                op.insert(
                    "security".into(),
                    json!([{ "ClientKey": [], "StaffBearer": [] }]),
                );
            }
            Access::PermissionAndRole(code, role) => {
                op.insert("x-permission".into(), Value::String(code.to_string()));
                op.insert("x-role".into(), Value::String(role.to_string()));
                op.insert(
                    "security".into(),
                    json!([{ "ClientKey": [], "StaffBearer": [] }]),
                );
            }
            Access::Login | Access::Authenticated => {}
        }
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
            .insert(method_key, Value::Object(op));
    }

    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Garda Inflasi Admin API (http-admin)",
            "version": "0.2.0"
        },
        "components": {
            "securitySchemes": {
                "ClientKey": { "type": "apiKey", "in": "header", "name": "X-Client-Key" },
                "StaffBearer": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" }
            }
        },
        "paths": Value::Object(paths)
    })
}
