//! Automatic non-breaking `ml` response enrichment & `X-Garda-Data-Env: prod` demo filtering middleware.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use domain::read_models::prediksi::{DataEnvMode, attach_ml_metadata, filter_demo_data};
use http::header;
use http_core::DataEnv;
use serde_json::json;

use crate::core::response::normalize_envelope_code;

const MAX_ENRICH_BYTES: usize = 16 * 1024 * 1024;

pub async fn ml_enrich_middleware(req: Request, next: Next) -> Response {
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
    let path = req.uri().path().to_string();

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
    filter_demo_data(&mut json_val, mode);
    attach_ml_metadata(
        &mut json_val,
        mode,
        Some(json!({ "engine": "mlv2-rust", "filtered_demo": mode == DataEnvMode::Prod })),
    );

    // Envelope normalization extracted to `http-api/src/core/response.rs` (ADR-08).
    normalize_envelope_code(&mut json_val, parts.status);

    let out = serde_json::to_vec(&json_val).unwrap_or_else(|_| bytes.to_vec());
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(out))
}
