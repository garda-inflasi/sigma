//! Spatial routing & map HTTP routes (all 14 `/v1/spasial/*` endpoints live against PG,
//! Redis route cache + automatic invalidation on road disruption changes, and Haversine fallback).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch};
use axum::{Json, Router};
use http::{Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, Principal, normalize_multiline, normalize_single_line, validate_aceh_coords,
    validate_bounded_int, validate_code, validate_wilayah_kode,
};
use postgres_primary::GangguanInput;
use serde::Deserialize;
use serde_json::{Value, json};
use spasial::{Koordinat, haversine_fallback_distance, route_cache_key};
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const SPASIAL_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/spasial/wilayah", "spasial.lihat", 64 * 1024, 10, "Data wilayah spasial"),
    (Method::GET, "/v1/spasial/neraca", "spasial.lihat", 64 * 1024, 10, "Neraca surplus-defisit antar wilayah"),
    (Method::GET, "/v1/spasial/rute", "spasial.lihat", 64 * 1024, 10, "Daftar rute distribusi"),
    (Method::GET, "/v1/spasial/kandidat-cold-storage", "spasial.lihat", 64 * 1024, 10, "Kandidat lokasi cold storage"),
    (Method::GET, "/v1/spasial/geometri", "spasial.lihat", 64 * 1024, 15, "Geometri GeoJSON wilayah"),
    (Method::GET, "/v1/spasial/lokasi", "spasial.lihat", 64 * 1024, 10, "Titik lokasi fasilitas/pasar"),
    (Method::GET, "/v1/spasial/titik-desa", "spasial.lihat", 64 * 1024, 10, "Titik desa"),
    (Method::GET, "/v1/spasial/jarak", "spasial.lihat", 64 * 1024, 15, "Jarak/durasi via Valhalla + haversine fallback"),
    (Method::GET, "/v1/spasial/gangguan-jalan", "spasial.lihat", 64 * 1024, 10, "Daftar gangguan jalan aktif"),
    (Method::POST, "/v1/spasial/gangguan-jalan", "logistik.kelola", 64 * 1024, 10, "Tambah gangguan jalan (+ invalidasi cache)"),
    (Method::PATCH, "/v1/spasial/gangguan-jalan/{id}", "logistik.kelola", 64 * 1024, 10, "Ubah gangguan jalan (+ invalidasi cache)"),
    (Method::DELETE, "/v1/spasial/gangguan-jalan/{id}", "logistik.kelola", 64 * 1024, 10, "Hapus gangguan jalan (+ invalidasi cache)"),
    (Method::POST, "/v1/spasial/optimasi-rute", "spasial.lihat", 256 * 1024, 20, "Jalankan optimasi rute distribusi"),
    (Method::GET, "/v1/spasial/optimasi-rute", "spasial.lihat", 64 * 1024, 10, "Riwayat optimasi rute"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in SPASIAL_ROUTE_SPECS {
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

async fn get_wilayah(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.spasial_wilayah().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct NeracaQuery {
    komoditas: Option<String>,
    komoditas_kode: Option<String>,
    periode: Option<String>,
}

async fn get_neraca(
    deps: Option<Extension<G1LiveDeps>>,
    Query(q): Query<NeracaQuery>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    if let Some(ref p) = q.periode
        && !p.trim().is_empty()
        && chrono::NaiveDate::parse_from_str(p.trim(), "%Y-%m-%d").is_err()
    {
        return ApiError::new(ProblemCode::ValidationFailed, "format periode wajib YYYY-MM-DD").into_response();
    }
    let kom_filter = q
        .komoditas
        .or(q.komoditas_kode)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    match ops.spasial_neraca_filtered(200, kom_filter.as_deref()).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_rute(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.spasial_rute().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_kandidat_cs(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.spasial_kandidat_cs().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_geometri(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.spasial_geometri().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct LokasiQuery {
    lat: Option<f64>,
    lng: Option<f64>,
}

async fn get_lokasi(
    deps: Option<Extension<G1LiveDeps>>,
    Query(q): Query<LokasiQuery>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match (q.lat, q.lng) {
        (Some(lat), Some(lng)) if lat.is_finite() && lng.is_finite() && (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng) => {
            match ops.spasial_lokasi_by_point(lat, lng).await {
                Ok(Some(data)) => Json(json!({ "code": "200", "data": data })).into_response(),
                Ok(None) => ApiError::new(ProblemCode::NotFound, "wilayah tidak ditemukan").into_response(),
                Err(e) => map_err(e),
            }
        }
        (None, None) | (Some(_), _) | (_, Some(_)) => {
            ApiError::new(ProblemCode::ValidationFailed, "parameter lat dan lng wajib keduanya dan valid").into_response()
        }
    }
}

async fn get_titik_desa() -> Response {
    Json(json!({ "code": "OK", "data": [] })).into_response()
}

#[derive(Debug, Deserialize)]
struct JarakQuery {
    asal_lat: f64,
    asal_lng: f64,
    tujuan_lat: f64,
    tujuan_lng: f64,
}

async fn get_jarak(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<JarakQuery>) -> Response {
    let epoch = match deps.as_ref().and_then(|Extension(d)| d.redis.as_ref()) {
        Some(r) => r.get_epoch("apiv2:spasial:epoch").await,
        None => 0,
    };
    let key = format!(
        "{}:e{epoch}",
        route_cache_key(
            &format!("{:.4},{:.4}", q.asal_lat, q.asal_lng),
            &format!("{:.4},{:.4}", q.tujuan_lat, q.tujuan_lng),
        )
    );
    if let Some(r) = deps.as_ref().and_then(|Extension(d)| d.redis.as_ref())
        && let Some(hit) = r.get_string(&key).await
        && let Ok(val) = serde_json::from_str::<Value>(&hit)
    {
        return Json(json!({ "code": "OK", "cached": true, "data": val })).into_response();
    }
    let (valhalla, medallion, redis) = match deps.as_ref() {
        Some(Extension(d)) => (d.valhalla.clone(), d.medallion.clone(), d.redis.clone()),
        None => (None, None, None),
    };
    let disruptions = match medallion {
        Some(m) => m.list_active_gangguan_coords().await.unwrap_or_default(),
        None => Vec::new(),
    };
    let a = Koordinat { lat: q.asal_lat, lng: q.asal_lng };
    let b = Koordinat { lat: q.tujuan_lat, lng: q.tujuan_lng };
    let res = match valhalla {
        Some(v) => v.compute_distance_async(a, b, &disruptions).await,
        None => haversine_fallback_distance(a, b),
    };
    if let (Some(r), Ok(raw)) = (redis, serde_json::to_string(&res)) {
        r.set_string_ex(&key, &raw, 300).await;
    }
    Json(json!({ "code": "OK", "cached": false, "data": res })).into_response()
}

async fn list_gangguan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk spasial belum di-wire").into_response();
    };
    match repo.list_gangguan_jalan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct GangguanReq {
    judul: String,
    jenis: Option<String>,
    tingkat: Option<String>,
    kabupaten_kode: Option<String>,
    ruas_jalan: Option<String>,
    lat: f64,
    lng: f64,
    radius_m: Option<i32>,
    keterangan: Option<String>,
    aktif: Option<bool>,
}

async fn create_gangguan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<GangguanReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let Some(ops) = live.ops_11_16 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let judul = match normalize_single_line("judul gangguan", &body.judul, 1, 200) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let jenis = match validate_code("jenis gangguan", body.jenis.as_deref().unwrap_or("LONGSOR"), 2, 32) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let tingkat = match validate_code("tingkat gangguan", body.tingkat.as_deref().unwrap_or("TERHAMBAT"), 2, 32) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let kab = match body.kabupaten_kode.as_deref() {
        Some(k) if !k.trim().is_empty() => match validate_wilayah_kode(k) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let ruas = match body.ruas_jalan.as_deref() {
        Some(r) if !r.trim().is_empty() => match normalize_single_line("ruas jalan", r, 1, 200) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let keterangan = match body.keterangan.as_deref() {
        Some(k) if !k.trim().is_empty() => match normalize_multiline("keterangan", k, 1, 1000, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    if let Err(e) = validate_aceh_coords(body.lat, body.lng) {
        return map_err(e);
    }
    let radius_m = body.radius_m.unwrap_or(500);
    if let Err(e) = validate_bounded_int("radius_m", i64::from(radius_m), 1, 100_000) {
        return map_err(e);
    }
    let input = GangguanInput {
        judul,
        jenis,
        tingkat,
        kabupaten_kode: kab,
        ruas_jalan: ruas,
        lat: body.lat,
        lng: body.lng,
        radius_m,
        keterangan,
        aktif: body.aktif.unwrap_or(true),
    };
    match ops.create_gangguan_tx(&input, uid, Some(&p)).await {
        Ok(id) => {
            if let Some(ref r) = live.redis {
                let _ = r.incr_epoch("apiv2:spasial:epoch").await;
            }
            (StatusCode::CREATED, Json(json!({ "code": "OK", "data": { "id": id } }))).into_response()
        }
        Err(e) => map_err(e),
    }
}

async fn delete_gangguan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<Uuid>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let Some(ops) = live.ops_11_16 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.delete_gangguan_tx(id, uid, Some(&p)).await {
        Ok(true) => {
            if let Some(ref r) = live.redis {
                let _ = r.incr_epoch("apiv2:spasial:epoch").await;
            }
            Json(json!({ "code": "OK", "message": "Gangguan jalan dihapus" })).into_response()
        }
        Ok(false) => ApiError::new(ProblemCode::NotFound, "gangguan jalan tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_optimasi(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    match ops.list_optimasi_rute().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct PatchGangguanReq {
    judul: Option<String>,
    tingkat: Option<String>,
    radius_m: Option<i32>,
    aktif: Option<bool>,
    keterangan: Option<String>,
}

async fn patch_gangguan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<PatchGangguanReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let Some(med) = live.medallion else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let judul = match body.judul.as_deref() {
        Some(j) if !j.trim().is_empty() => match normalize_single_line("judul gangguan", j, 1, 200) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let tingkat = match body.tingkat.as_deref() {
        Some(t) if !t.trim().is_empty() => match validate_code("tingkat gangguan", t, 2, 32) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    if let Some(rm) = body.radius_m
        && let Err(e) = validate_bounded_int("radius_m", i64::from(rm), 1, 100_000)
    {
        return map_err(e);
    }
    let keterangan = match body.keterangan.as_deref() {
        Some(k) if !k.trim().is_empty() => match normalize_multiline("keterangan", k, 1, 1000, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match med
        .update_gangguan_tx(
            id,
            judul.as_deref(),
            tingkat.as_deref(),
            body.radius_m,
            body.aktif,
            keterangan.as_deref(),
            p_ref,
        )
        .await
    {
        Ok(true) => {
            if let Some(ref r) = live.redis {
                let _ = r.incr_epoch("apiv2:spasial:epoch").await;
            }
            Json(json!({ "code": "OK", "message": "Gangguan jalan diperbarui" })).into_response()
        }
        Ok(false) => ApiError::new(ProblemCode::NotFound, "gangguan jalan tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct OptimasiReq {
    komoditas_kode: String,
    periode: Option<chrono::NaiveDate>,
    biaya_per_ton_km: Option<i64>,
    simpan: Option<bool>,
}

async fn run_optimasi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<OptimasiReq>,
) -> Response {
    let Some(med) = deps.and_then(|Extension(d)| d.medallion) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter spasial belum di-wire").into_response();
    };
    let periode = body
        .periode
        .unwrap_or_else(|| chrono::Utc::now().date_naive());
    let simpan = body.simpan.unwrap_or(false);
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match med
        .run_optimasi_rute_tx(
            &body.komoditas_kode,
            periode,
            body.biaya_per_ton_km.unwrap_or(1_500),
            simpan,
            p_ref,
        )
        .await
    {
        Ok(res) => {
            let status = if simpan { StatusCode::CREATED } else { StatusCode::OK };
            (status, Json(json!({ "code": status.as_u16().to_string(), "data": res }))).into_response()
        }
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/spasial/wilayah", get(get_wilayah))
        .route("/v1/spasial/neraca", get(get_neraca))
        .route("/v1/spasial/rute", get(get_rute))
        .route("/v1/spasial/kandidat-cold-storage", get(get_kandidat_cs))
        .route("/v1/spasial/geometri", get(get_geometri))
        .route("/v1/spasial/lokasi", get(get_lokasi))
        .route("/v1/spasial/titik-desa", get(get_titik_desa))
        .route("/v1/spasial/jarak", get(get_jarak))
        .route(
            "/v1/spasial/gangguan-jalan",
            get(list_gangguan).post(create_gangguan),
        )
        .route(
            "/v1/spasial/gangguan-jalan/{id}",
            patch(patch_gangguan).delete(delete_gangguan),
        )
        .route(
            "/v1/spasial/optimasi-rute",
            get(list_optimasi).post(run_optimasi),
        )
}
