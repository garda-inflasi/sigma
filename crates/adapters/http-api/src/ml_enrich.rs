//! Automatic non-breaking `ml` response enrichment & `X-Garda-Data-Env: prod` demo filtering middleware.

use std::collections::BTreeMap;

use axum::body::{Body, to_bytes};
use axum::extract::{MatchedPath, Query, Request};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::read_models::prediksi::{DataEnvMode, attach_ml_metadata, filter_demo_data};
use http::{Method, header};
use http_core::DataEnv;
use serde_json::json;

use crate::core::response::normalize_envelope_code;
use crate::live::G1LiveDeps;
use crate::ml_lampiran::{Permintaan, blok_untuk, lampiran};

const MAX_ENRICH_BYTES: usize = 16 * 1024 * 1024;

/// Request details for the ML attachment; `None` on routes that get no ML results.
fn permintaan_lampiran(req: &Request) -> Option<Permintaan> {
    let rute = req.extensions().get::<MatchedPath>()?.as_str().to_string();
    if req.method() != Method::GET || blok_untuk(&rute).is_empty() {
        return None;
    }
    let query = Query::<BTreeMap<String, String>>::try_from_uri(req.uri()).map(|q| q.0).unwrap_or_default();
    Some(Permintaan {
        akhir: req.uri().path().rsplit('/').next().unwrap_or_default().to_string(),
        query,
        principal: req.extensions().get::<kernel::Principal>().cloned(),
        rute,
    })
}

pub async fn ml_enrich_middleware(mut req: Request, next: Next) -> Response {
    let requested_env = req
        .extensions()
        .get::<DataEnv>()
        .copied()
        .unwrap_or_else(|| DataEnv::from_headers(req.headers()));
    // SEC-08: Only allow `staging` view in non-production environments or for principals
    // explicitly authorized to inspect non-production/demo data.
    let can_view_staging = !matches!(
        std::env::var("APP_ENV").as_deref(),
        Ok("production") | Ok("prod")
    ) || req
        .extensions()
        .get::<kernel::Principal>()
        .is_some_and(|p| p.has_permission("pengguna.kelola") || p.has_role("ADMIN_SISTEM"));
    let data_env = if requested_env == DataEnv::Staging && !can_view_staging {
        DataEnv::Prod
    } else {
        requested_env
    };
    // Handlers that pick rows by environment must see the one that is really served.
    req.extensions_mut().insert(data_env);
    let path = req.uri().path().to_string();
    let deps = req.extensions().get::<G1LiveDeps>().cloned();
    let permintaan = permintaan_lampiran(&req);

    // Only enrich JSON responses under `/v1/` (skip streaming SSE, CSV, binary photo, OpenAPI).
    let eligible = path.starts_with("/v1/")
        && !path.ends_with("/stream")
        && !path.ends_with("/foto")
        && !path.ends_with("/export")
        && !path.ends_with("/ekspor");

    let resp = next.run(req).await;
    if !eligible {
        return resp;
    }
    let is_json = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("application/json"));
    if !is_json || !resp.status().is_success() {
        return resp;
    }

    let (mut parts, body) = resp.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_ENRICH_BYTES).await else {
        tracing::warn!(path = %path, max_bytes = MAX_ENRICH_BYTES, "response exceeded ml_enrich buffer limit");
        return http_core::ApiError::new(
            http_core::ProblemCode::InternalError,
            "Ukuran respons melebihi batas buffer server",
        )
        .into_response();
    };
    let Ok(mut json_val) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Response::from_parts(parts, Body::from(bytes));
    };

    let mode = match data_env {
        DataEnv::Prod => DataEnvMode::Prod,
        DataEnv::Staging => DataEnvMode::Staging,
    };
    if let Some(data) = json_val.get_mut("data") {
        filter_demo_data(data, mode);
    }
    let mut ml = match (permintaan, mode) {
        (Some(p), DataEnvMode::Prod) => lampiran(deps.as_ref(), &p).await,
        (Some(_), DataEnvMode::Staging) => {
            json!({ "tersedia": false, "alasan": "MODE_STAGING", "data_utama": "POSTGRES" })
        }
        (None, _) => json!({}),
    };
    ml["engine"] = json!("mlv2-rust");
    ml["filtered_demo"] = json!(mode == DataEnvMode::Prod);
    attach_ml_metadata(&mut json_val, mode, Some(ml));

    // Envelope normalization extracted to `http-api/src/core/response.rs` (ADR-08).
    normalize_envelope_code(&mut json_val, parts.status);

    let out = serde_json::to_vec(&json_val).unwrap_or_else(|_| bytes.to_vec());
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(out))
}
