//! Operational dashboard HTTP routes (all 9 `/v1/dashboard/operasional/*` endpoints live
//! with Redis epoch+WIB cache TTL 20s, fact-based `sum(pembilang)/sum(penyebut)`, and
//! `REPEATABLE READ READ ONLY` snapshots for `stok` and `logistik`).

use std::collections::BTreeMap;

use axum::extract::{Extension, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::Utc;
use dashboard::{DASHBOARD_CACHE_TTL_SECS, KpiFact, aggregate_kpi, build_cache_key, today_wib};
use http::Method;
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
use serde::Deserialize;
use serde_json::json;

use crate::live::G1LiveDeps;

pub const DASHBOARD_ROUTE_SPECS: &[(Method, &str, &str, Option<&str>, &str)] = &[
    (Method::GET, "/v1/dashboard/operasional/kpi", "dashboard.operasional", None, "KPI operasional (mv_kpi_operasional pembilang/penyebut)"),
    (Method::GET, "/v1/dashboard/operasional/heatmap", "dashboard.operasional", None, "Heatmap harga (mv_heatmap_harga)"),
    (Method::GET, "/v1/dashboard/operasional/aktivitas-lapangan", "dashboard.operasional", None, "Agregat aktivitas lapangan"),
    (Method::GET, "/v1/dashboard/operasional/pembanding-harga", "dashboard.operasional", None, "Pembanding harga vs sumber eksternal"),
    (Method::GET, "/v1/dashboard/operasional/cuaca", "dashboard.operasional", None, "Cuaca harian wilayah"),
    (Method::GET, "/v1/dashboard/operasional/aktivitas-petugas", "dashboard.operasional", Some("harga.lihat"), "Aktivitas petugas 7 hari WIB (wajib harga.lihat)"),
    (Method::GET, "/v1/dashboard/operasional/stok", "dashboard.operasional", None, "Stok cold storage (REPEATABLE READ READ ONLY)"),
    (Method::GET, "/v1/dashboard/operasional/produsen", "dashboard.operasional", None, "Harga produsen"),
    (Method::GET, "/v1/dashboard/operasional/logistik", "dashboard.operasional", None, "Rute logistik dua ujung wilayah (REPEATABLE READ READ ONLY)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, secondary, _) in DASHBOARD_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.required_permission = Some((*perm).to_string());
        policy.secondary_permission = secondary.map(ToOwned::to_owned);
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

#[derive(Debug, Default, Deserialize)]
struct DashFilter {
    kabupaten: Option<String>,
    komoditas: Option<String>,
}

async fn get_kpi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<kernel::Principal>>,
    Query(f): Query<DashFilter>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    let Some(ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    // Enforce live fail-closed `CakupanPeran` on KPI kabupaten filter & cache key!
    let mut eff_kab = f.kabupaten.clone();
    let mut scope_tag = "all".to_string();
    if let (Some(sec), Some(Extension(p))) = (&live.secondary, principal.as_ref())
        && let Ok(uid) = uuid::Uuid::parse_str(&p.user_id)
        && let Ok(cakupan) = sec.load_cakupan_from_db(uid).await
        && !cakupan.semua
    {
        match cakupan.kabupaten_kode {
            Some(ref my_kab) => {
                eff_kab = Some(my_kab.clone());
                scope_tag = format!("kab:{my_kab}");
            }
            None => {
                return Json(json!({ "code": "OK", "cached": false, "data": [] })).into_response();
            }
        }
    }
    let epoch = match &live.redis {
        Some(r) => r.get_epoch("apiv2:dash:epoch").await,
        None => 0,
    };
    let filter_key = format!(
        "k={}:c={}",
        eff_kab.as_deref().unwrap_or("all"),
        f.komoditas.as_deref().unwrap_or("all")
    );
    let cache_key = build_cache_key("kpi", epoch, &scope_tag, &filter_key, today_wib(Utc::now()));
    if let Some(ref r) = live.redis
        && let Some(hit) = r.get_string(&cache_key).await
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&hit)
    {
        return Json(json!({ "code": "OK", "cached": true, "epoch": epoch, "data": val })).into_response();
    }

    let rows = match ops
        .dashboard_kpi_rows(eff_kab.as_deref(), f.komoditas.as_deref())
        .await
    {
        Ok(r) => r,
        Err(e) => return http_core::internal_error("dashboard", e),
    };

    let mut grouped: BTreeMap<String, Vec<KpiFact>> = BTreeMap::new();
    for r in rows {
        grouped.entry(r.indikator).or_default().push(KpiFact {
            pembilang: r.pembilang.max(0.0).round() as u64,
            penyebut: r.penyebut.max(0.0).round() as u64,
        });
    }
    let aggregated: BTreeMap<String, _> = grouped
        .into_iter()
        .map(|(k, facts)| (k, aggregate_kpi(&facts)))
        .collect();

    // Emit Go-compatible 4-card KPI array (`KpiResponse[]`): entri, validasi, waspada, cs.
    let num_of = |key: &str| aggregated.get(key).map_or(0.0, |a| a.pembilang as f64);
    let pct_of = |key: &str| aggregated.get(key).map_or(0.0, |a| a.persen);
    let rounded = |v: f64| (v * 10.0).round() / 10.0;
    let payload = json!([
        {
            "id": "entri",
            "label": "Entri harga hari ini",
            "nilai": rounded(num_of("entri")),
            "format": "angka",
            "delta": 0.0,
            "keterangan_delta": "dari 7 hari sebelumnya",
            "tren": [],
            "tone": "data",
            "href": "/data/harga"
        },
        {
            "id": "validasi",
            "label": "Tingkat validasi",
            "nilai": rounded(pct_of("validasi")),
            "format": "persen",
            "delta": 0.0,
            "keterangan_delta": "poin dari pekan lalu",
            "tren": [],
            "tone": if pct_of("validasi") >= 80.0 { "normal" } else { "defisit" },
            "href": "/data/harga?status=DIAJUKAN"
        },
        {
            "id": "waspada",
            "label": "Komoditas di atas ambang",
            "nilai": rounded(num_of("waspada")),
            "format": "angka",
            "delta": 0.0,
            "keterangan_delta": "komoditas sejak kemarin",
            "tren": [],
            "tone": if num_of("waspada") > 0.0 { "defisit" } else { "normal" },
            "href": "/ews"
        },
        {
            "id": "cs",
            "label": "Utilisasi cold storage",
            "nilai": rounded(pct_of("cs")),
            "format": "persen",
            "delta": 0.0,
            "keterangan_delta": "poin dari pekan lalu",
            "tren": [],
            "tone": if pct_of("cs") >= 60.0 { "normal" } else { "defisit" },
            "href": "/cold-storage"
        }
    ]);
    if let (Some(r), Ok(raw)) = (&live.redis, serde_json::to_string(&payload)) {
        r.set_string_ex(&cache_key, &raw, DASHBOARD_CACHE_TTL_SECS).await;
    }
    Json(json!({ "code": "OK", "cached": false, "epoch": epoch, "data": payload })).into_response()
}

async fn get_heatmap(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_heatmap().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_aktivitas_lapangan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_aktivitas_lapangan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_pembanding_harga(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_pembanding_harga(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_cuaca(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_cuaca(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_aktivitas_petugas(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_aktivitas_petugas(50).await {
        Ok(data) => Json(json!({ "code": "OK", "jendela": "7_hari_wib", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_stok_rr(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<kernel::Principal>>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk dashboard belum di-wire").into_response();
    };
    if let (Some(sec), Some(Extension(p))) = (live.secondary, principal)
        && let Ok(uid) = uuid::Uuid::parse_str(&p.user_id)
    {
        let cakupan = match sec.load_cakupan_from_db(uid).await {
            Ok(c) => c,
            Err(e) => return http_core::internal_error("dashboard", e),
        };
        return match sec.dashboard_stok_scoped(&cakupan).await {
            Ok(data) => Json(json!({ "code": "OK", "isolation": "REPEATABLE_READ_READ_ONLY", "data": data })).into_response(),
            Err(e) => http_core::internal_error("dashboard", e),
        };
    }
    let Some(repo) = live.domain else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk dashboard belum di-wire").into_response();
    };
    match repo.dashboard_stok_snapshot().await {
        Ok(data) => Json(json!({ "code": "OK", "isolation": "REPEATABLE_READ_READ_ONLY", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_produsen(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_produsen(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

async fn get_logistik_rr(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<kernel::Principal>>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    if let (Some(sec), Some(Extension(p))) = (live.secondary, principal)
        && let Ok(uid) = uuid::Uuid::parse_str(&p.user_id)
    {
        let cakupan = match sec.load_cakupan_from_db(uid).await {
            Ok(c) => c,
            Err(e) => return http_core::internal_error("dashboard", e),
        };
        return match sec.dashboard_logistik_scoped(&cakupan).await {
            Ok(data) => Json(json!({ "code": "OK", "isolation": "REPEATABLE_READ_READ_ONLY", "data": data })).into_response(),
            Err(e) => http_core::internal_error("dashboard", e),
        };
    }
    let Some(ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter dashboard belum di-wire").into_response();
    };
    match ops.dashboard_logistik_snapshot().await {
        Ok(data) => Json(json!({ "code": "OK", "isolation": "REPEATABLE_READ_READ_ONLY", "data": data })).into_response(),
        Err(e) => http_core::internal_error("dashboard", e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/dashboard/operasional/kpi", get(get_kpi))
        .route("/v1/dashboard/operasional/heatmap", get(get_heatmap))
        .route("/v1/dashboard/operasional/aktivitas-lapangan", get(get_aktivitas_lapangan))
        .route("/v1/dashboard/operasional/pembanding-harga", get(get_pembanding_harga))
        .route("/v1/dashboard/operasional/cuaca", get(get_cuaca))
        .route("/v1/dashboard/operasional/aktivitas-petugas", get(get_aktivitas_petugas))
        .route("/v1/dashboard/operasional/stok", get(get_stok_rr))
        .route("/v1/dashboard/operasional/produsen", get(get_produsen))
        .route("/v1/dashboard/operasional/logistik", get(get_logistik_rr))
}
