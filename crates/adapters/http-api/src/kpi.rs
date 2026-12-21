//! KPI HTTP routes (3 `/v1/kpi*` endpoints, live G1 slice).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
use kpi::{KpiItem, export_kpis_csv};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;

pub const KPI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/kpi", "kpi.lihat", 64 * 1024, 10, "Daftar indikator KPI"),
    (Method::GET, "/v1/kpi/export", "kpi.lihat", 64 * 1024, 15, "Ekspor KPI CSV/JSON (aman formula injection)"),
    (Method::GET, "/v1/kpi/{kode}/riwayat", "kpi.lihat", 64 * 1024, 10, "Riwayat nilai KPI per kode"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in KPI_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

/// Three years of monthly values.
const BATAS_RIWAYAT: i64 = 36;

#[derive(Debug, Default, Deserialize)]
struct KpiQuery {
    wilayah: Option<String>,
    format: Option<String>,
}

async fn list_kpi(
    deps: Option<Extension<G1LiveDeps>>,
    Query(q): Query<KpiQuery>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };
    let Some(pg) = live.pg else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };

    let wilayah = q.wilayah.as_deref().filter(|s| !s.is_empty());
    let cache_key = format!("apiv2:kpi:{}", wilayah.unwrap_or("all"));
    if let Some(ref redis) = live.redis
        && let Some(cached) = redis.get_string(&cache_key).await
        && let Ok(val) = serde_json::from_str::<Value>(&cached)
    {
        return Json(val).into_response();
    }

    match pg.list_kpi(wilayah).await {
        Ok(items) => {
            let body = json!({
                "code": "OK",
                "message": "Daftar KPI berhasil diambil",
                "data": items
            });
            if let Some(ref redis) = live.redis
                && let Ok(s) = serde_json::to_string(&body)
            {
                redis.set_string_ex(&cache_key, &s, 20).await;
            }
            Json(body).into_response()
        }
        Err(e) => http_core::internal_error("kpi", e),
    }
}

async fn export_kpi(
    deps: Option<Extension<G1LiveDeps>>,
    Query(q): Query<KpiQuery>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };
    let Some(pg) = live.pg else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };

    let wilayah = q.wilayah.as_deref().filter(|s| !s.is_empty());
    match pg.list_kpi(wilayah).await {
        Ok(items) => {
            if q.format.as_deref() == Some("json") {
                return Json(json!({ "code": "OK", "data": items })).into_response();
            }
            let csv_items: Vec<KpiItem> = items
                .into_iter()
                .map(|i| KpiItem {
                    kode: i.kode,
                    nama: i.nama,
                    nilai: i.nilai.as_ref().map_or(0.0, |n| n.nilai),
                    target: i.target.as_ref().map_or(0.0, |t| t.nilai),
                    satuan: i.satuan,
                    diperbarui_pada: i
                        .nilai
                        .map_or_else(chrono::Utc::now, |n| n.dihitung_pada),
                })
                .collect();
            let csv = export_kpis_csv(&csv_items);
            let mut resp = Response::new(axum::body::Body::from(csv));
            *resp.status_mut() = StatusCode::OK;
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            resp.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"kpi.csv\""),
            );
            resp
        }
        Err(e) => http_core::internal_error("kpi", e),
    }
}

async fn riwayat_kpi(
    deps: Option<Extension<G1LiveDeps>>,
    Path(kode): Path<String>,
    Query(q): Query<KpiQuery>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };
    let Some(pg) = live.pg else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "adapter postgres-primary untuk KPI belum di-wire",
        )
        .into_response();
    };
    let wilayah = q.wilayah.as_deref().filter(|s| !s.is_empty());
    match pg.kpi_riwayat(&kode, wilayah, BATAS_RIWAYAT).await {
        Ok(Some((kpi, riwayat))) => Json(json!({ "code": "OK", "data": { "kpi": kpi, "riwayat": riwayat } })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "Indikator kinerja tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("kpi", e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/kpi", get(list_kpi))
        .route("/v1/kpi/export", get(export_kpi))
        .route("/v1/kpi/{kode}/riwayat", get(riwayat_kpi))
}
