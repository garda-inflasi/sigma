//! Price & validation HTTP routes (all 10 `/v1/harga*` endpoints live against PG,
//! including 3-role SoD enforcement & `DITOLAK` audit logging).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderMap, Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, MAX_BULK_ITEMS, MAX_REASONABLE_PRICE_IDR, Principal, normalize_multiline,
    validate_aceh_coords, validate_code, validate_komoditas_kode, validate_price_idr,
};
use postgres_primary::CreateHargaInput;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const HARGA_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/harga", "harga.lihat", 64 * 1024, 10, "Daftar entri harga terfilter cakupan"),
    (Method::GET, "/v1/harga/ringkasan", "harga.lihat", 64 * 1024, 10, "Ringkasan statistik harga"),
    (Method::GET, "/v1/harga/tren", "harga.lihat", 64 * 1024, 10, "Tren harga harian/periodik"),
    (Method::GET, "/v1/harga/saya", "harga.input", 64 * 1024, 10, "Entri harga milik pemanggil"),
    (Method::GET, "/v1/harga/{id}", "harga.lihat", 64 * 1024, 10, "Detail entri harga"),
    (Method::GET, "/v1/harga/{id}/riwayat", "harga.lihat", 64 * 1024, 10, "Riwayat status entri harga"),
    (Method::GET, "/v1/harga/{id}/versi", "harga.lihat", 64 * 1024, 10, "Versi entri harga"),
    (Method::GET, "/v1/harga/{id}/lineage", "harga.lihat", 64 * 1024, 10, "Lineage data harga"),
    (Method::POST, "/v1/harga", "harga.input", 64 * 1024, 10, "Input entri harga"),
    (Method::POST, "/v1/harga/bulk", "harga.validasi", 256 * 1024, 15, "Aksi massal validasi/publikasi/input"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in HARGA_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

#[derive(Debug, Default, Deserialize)]
struct HargaQuery { page: Option<i64>, limit: Option<i64> }

#[derive(Debug, Default, Deserialize)]
struct TrenQuery { komoditas: Option<String>, limit: Option<i64> }

#[derive(Debug, Deserialize)]
pub struct CreateHargaReq {
    pub komoditas_kode: String,
    pub pasar_id: String,
    pub tipe: Option<String>,
    pub harga: i32,
    pub satuan: Option<String>,
    pub catatan: Option<String>,
    pub idempotency_key: Option<String>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct BulkHargaReq {
    ids: Vec<i64>,
    aksi: String,
    alasan: Option<String>,
}

async fn list_harga(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<HargaQuery>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk harga belum di-wire").into_response();
    };
    let limit = q.limit.unwrap_or(100).clamp(1, 1000);
    let page = q.page.unwrap_or(1).max(1);
    let offset = (page - 1) * limit;

    // Fail-closed dynamic `CakupanPeran` loaded live from PostgreSQL!
    if let (Some(sec), Some(Extension(p))) = (live.secondary, principal)
        && let Ok(uid) = Uuid::parse_str(&p.user_id)
    {
        let cakupan = match sec.load_cakupan_from_db(uid).await {
            Ok(c) => c,
            Err(e) => return map_err(e),
        };
        return match sec.list_harga_scoped(&cakupan, limit, offset).await {
            Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
            Err(e) => map_err(e),
        };
    }
    let Some(repo) = live.domain else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk harga belum di-wire").into_response();
    };
    match repo.list_harga(limit, offset).await {
        Ok((data, total)) => Json(json!({ "code": "OK", "data": data, "meta": { "total": total, "page": page, "limit": limit } })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn ringkasan_harga(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.harga_ringkasan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn tren_harga(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<TrenQuery>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.harga_tren(q.komoditas.as_deref(), q.limit.unwrap_or(90)).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_saya(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<HargaQuery>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.list_harga_saya(uid, q.limit.unwrap_or(50)).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_detail(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    let Some(ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    // Out-of-scope entries return 404 (matching Go `GetHargaByID`, never leaks existence).
    if let (Some(sec), Some(Extension(p))) = (live.secondary, principal)
        && let Ok(uid) = Uuid::parse_str(&p.user_id)
    {
        let cakupan = match sec.load_cakupan_from_db(uid).await {
            Ok(c) => c,
            Err(e) => return map_err(e),
        };
        match sec.get_harga_scope_owner(id).await {
            Ok(Some((kab, owner))) => {
                if !cakupan.allows_entry(Some(&kab), owner) {
                    return ApiError::new(ProblemCode::NotFound, "entri harga tidak ditemukan")
                        .into_response();
                }
            }
            Ok(None) => {
                return ApiError::new(ProblemCode::NotFound, "entri harga tidak ditemukan")
                    .into_response();
            }
            Err(e) => return map_err(e),
        }
    }
    match ops.get_harga_detail(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "entri harga tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_riwayat(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.get_harga_riwayat(id).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_versi(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.get_harga_versi(id).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_lineage(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    match ops.get_harga_lineage(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "entri harga tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

/// Shared handler used by both `POST /v1/harga` and `POST /v1/lapangan/harga`.
pub async fn kirim_lapangan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<CreateHargaReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    let komoditas_kode = match validate_komoditas_kode(&body.komoditas_kode) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let pasar_id = match validate_code("pasar_id", &body.pasar_id, 1, 64) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    if let Err(e) = validate_price_idr(i64::from(body.harga), 1, MAX_REASONABLE_PRICE_IDR) {
        return map_err(e);
    }
    if let (Some(lat), Some(lng)) = (body.lat, body.lng)
        && let Err(e) = validate_aceh_coords(lat, lng)
    {
        return map_err(e);
    }
    let catatan = match body.catatan.as_deref() {
        Some(c) if !c.trim().is_empty() => match normalize_multiline("catatan", c, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let tipe = match validate_code("tipe harga", body.tipe.as_deref().unwrap_or("KONSUMEN"), 2, 32) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let satuan = match validate_code("satuan", body.satuan.as_deref().unwrap_or("kg"), 1, 24) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let header_idemp = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let idempotency_key = match header_idemp.or(body.idempotency_key) {
        Some(k) if !k.trim().is_empty() => match validate_code("idempotency_key", &k, 1, 128) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let input = CreateHargaInput {
        komoditas_kode,
        pasar_id,
        tipe,
        harga: body.harga,
        satuan,
        catatan,
        idempotency_key,
        lat: body.lat,
        lng: body.lng,
    };
    match ops.create_harga_tx(uid, &p.role, &input, Some(&p)).await {
        Ok((id, replayed)) => (
            if replayed { StatusCode::OK } else { StatusCode::CREATED },
            Json(json!({ "code": "OK", "replayed": replayed, "data": { "id": id } })),
        )
            .into_response(),
        Err(e) => map_err(e),
    }
}

async fn bulk_harga(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkHargaReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    let Some(ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter harga belum di-wire").into_response();
    };
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Err(e) = validate_code("aksi", &body.aksi, 2, 32) {
        return map_err(e);
    }
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_multiline("alasan", a, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    // Filter bulk IDs through live fail-closed `CakupanPeran` before mutating.
    let mut allowed_ids = body.ids.clone();
    if let Some(ref sec) = live.secondary {
        let cakupan = match sec.load_cakupan_from_db(uid).await {
            Ok(c) => c,
            Err(e) => return map_err(e),
        };
        if !cakupan.semua {
            let mut filtered = Vec::with_capacity(allowed_ids.len());
            for id in allowed_ids {
                match sec.get_harga_scope_owner(id).await {
                    Ok(Some((kab, owner))) => {
                        if cakupan.allows_entry(Some(&kab), owner) {
                            filtered.push(id);
                        }
                    }
                    Ok(None) => {}
                    Err(e) => return map_err(e),
                }
            }
            allowed_ids = filtered;
        }
    }
    match ops.bulk_harga_action(&allowed_ids, &body.aksi, uid, &p.role, alasan.as_deref(), Some(&p)).await {
        Ok(updated) => {
            // Bump distributed dashboard cache epoch on validate/publish.
            if let Some(ref redis) = live.redis
                && let Err(err) = redis.incr_epoch("apiv2:dash:epoch").await
            {
                tracing::warn!(error = %err, key = "apiv2:dash:epoch", "gagal menaikkan epoch cache dashboard setelah bulk harga");
            }
            Json(json!({ "code": "OK", "data": { "updated": updated } })).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/harga", get(list_harga).post(kirim_lapangan))
        .route("/v1/harga/ringkasan", get(ringkasan_harga))
        .route("/v1/harga/tren", get(tren_harga))
        .route("/v1/harga/saya", get(list_saya))
        .route("/v1/harga/bulk", post(bulk_harga))
        .route("/v1/harga/{id}", get(get_detail))
        .route("/v1/harga/{id}/riwayat", get(get_riwayat))
        .route("/v1/harga/{id}/versi", get(get_versi))
        .route("/v1/harga/{id}/lineage", get(get_lineage))
}
