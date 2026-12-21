//! Cold storage & telemetry HTTP routes (7 `/v1/cold-storage*` endpoints live against PG,
//! including batch `UNNEST` telemetry insert & `SELECT ... FOR UPDATE` anti-negative stock).

use std::time::Duration;

use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use cold_storage::JenisTransaksiStok;
use http::{HeaderMap, Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, MAX_BULK_ITEMS, Principal, normalize_multiline, validate_bounded_int,
    validate_code, validate_enum, validate_name, validate_positive_f64,
};
use postgres_primary::TelemetriBatchItem;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const COLD_STORAGE_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/cold-storage", "coldstorage.lihat", 64 * 1024, 10, "Daftar fasilitas, lot, dan ringkasan risiko"),
    (Method::POST, "/v1/cold-storage/bulk", "coldstorage.kelola", 256 * 1024, 15, "Aksi massal fasilitas/stok"),
    (Method::GET, "/v1/cold-storage/fasilitas/{id}", "coldstorage.lihat", 64 * 1024, 10, "Detail fasilitas + lot + telemetri"),
    (Method::PATCH, "/v1/cold-storage/fasilitas/{id}", "coldstorage.kelola", 64 * 1024, 10, "Ubah konfigurasi/ambang suhu"),
    (Method::POST, "/v1/cold-storage/telemetri", "coldstorage.kelola", 64 * 1024, 10, "Ingest telemetri suhu tunggal"),
    (Method::POST, "/v1/cold-storage/telemetri/batch", "coldstorage.kelola", 256 * 1024, 15, "Ingest telemetri suhu batch (partisi 000127)"),
    (Method::POST, "/v1/cold-storage/transaksi", "coldstorage.kelola", 64 * 1024, 10, "Transaksi stok atomik (pindah_stok mengizinkan logistik.kelola)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in COLD_STORAGE_ROUTE_SPECS {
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

async fn list_cs(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk cold-storage belum di-wire").into_response();
    };
    match repo.list_cold_storage().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_fasilitas_detail(deps: Option<Extension<G1LiveDeps>>, Path(id_or_kode): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let uuid = match ops.resolve_cold_storage_id(&id_or_kode).await {
        Ok(Some(u)) => u,
        Ok(None) => return ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
        Err(e) => return map_err(e),
    };
    match ops.get_cold_storage_detail(uuid).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct TelemetriReq {
    fasilitas_id: String,
    suhu_c: f64,
    kelembapan_pct: Option<f64>,
    waktu: Option<DateTime<Utc>>,
    sumber: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum TelemetriBody {
    Wrapped { pembacaan: Vec<TelemetriReq> },
    Single(TelemetriReq),
}

async fn ingest_one(
    deps: Option<Extension<G1LiveDeps>>,
    LimitedJson(body): LimitedJson<TelemetriBody>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let reqs = match body {
        TelemetriBody::Wrapped { pembacaan } => pembacaan,
        TelemetriBody::Single(one) => vec![one],
    };
    if reqs.is_empty() {
        return ApiError::new(ProblemCode::ValidationFailed, "daftar pembacaan tidak boleh kosong").into_response();
    }
    let mut diterima = 0u64;
    let mut duplikat = 0u64;
    let mut di_luar_rentang = Vec::new();
    for r in reqs {
        let fas_uuid = match ops.resolve_cold_storage_id(&r.fasilitas_id).await {
            Ok(Some(u)) => u,
            Ok(None) => return ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
            Err(e) => return map_err(e),
        };
        let waktu = r.waktu.unwrap_or_else(Utc::now);
        let item = TelemetriBatchItem {
            fasilitas_id: fas_uuid,
            waktu,
            suhu_c: r.suhu_c,
            kelembapan_pct: r.kelembapan_pct,
            sumber: r.sumber.unwrap_or_else(|| "MANUAL".into()),
        };
        let inserted = match ops.ingest_telemetri_batch(&[item]).await {
            Ok(n) => n,
            Err(e) => return map_err(e),
        };
        if inserted == 0 {
            duplikat += 1;
        } else {
            diterima += inserted;
            match ops.get_cold_storage_detail(fas_uuid).await {
                Ok(Some(detail)) => {
                    let fas = &detail["fasilitas"];
                    let lo = fas["batas_min_c"].as_f64();
                    let hi = fas["batas_maks_c"].as_f64();
                    let out = match (lo, hi) {
                        (Some(mn), _) if r.suhu_c < mn => true,
                        (_, Some(mx)) if r.suhu_c > mx => true,
                        _ => false,
                    };
                    if out {
                        di_luar_rentang.push(json!({
                            "fasilitas_id": fas_uuid,
                            "waktu": waktu,
                            "suhu_c": r.suhu_c,
                            "batas_min_c": lo.unwrap_or(0.0),
                            "batas_maks_c": hi.unwrap_or(0.0),
                        }));
                    }
                }
                Ok(None) => {
                    tracing::warn!(fasilitas_id = %fas_uuid, "detail fasilitas cold storage tidak ditemukan saat cek ambang suhu");
                }
                Err(err) => {
                    tracing::warn!(error = %err, fasilitas_id = %fas_uuid, "gagal mengambil ambang suhu cold storage");
                }
            }
        }
    }
    Json(json!({
        "code": "200",
        "data": {
            "diterima": diterima,
            "duplikat": duplikat,
            "inserted": diterima,
            "di_luar_rentang": di_luar_rentang,
        }
    }))
    .into_response()
}

async fn ingest_batch(
    deps: Option<Extension<G1LiveDeps>>,
    LimitedJson(items): LimitedJson<Vec<TelemetriReq>>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let mut batch = Vec::with_capacity(items.len());
    for b in items {
        let fas_uuid = match ops.resolve_cold_storage_id(&b.fasilitas_id).await {
            Ok(Some(u)) => u,
            Ok(None) => return ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
            Err(e) => return map_err(e),
        };
        batch.push(TelemetriBatchItem {
            fasilitas_id: fas_uuid,
            waktu: b.waktu.unwrap_or_else(Utc::now),
            suhu_c: b.suhu_c,
            kelembapan_pct: b.kelembapan_pct,
            sumber: b.sumber.unwrap_or_else(|| "BATCH".into()),
        });
    }
    match ops.ingest_telemetri_batch(&batch).await {
        Ok(inserted) => (StatusCode::CREATED, Json(json!({ "code": "201", "data": { "inserted": inserted } }))).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct TransaksiReq {
    lot_id: i64,
    jenis: JenisTransaksiStok,
    volume_ton: f64,
    alasan: Option<String>,
}

async fn transaksi_stok(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<TransaksiReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    if let Err(e) = body
        .jenis
        .ensure_authorized(p.has_permission("coldstorage.kelola"), p.has_permission("logistik.kelola"))
    {
        return map_err(e);
    }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let idemp_key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(k) = idemp_key
        && let Err(e) = validate_code("idempotency-key", k, 1, 128)
    {
        return map_err(e);
    }
    if let Err(e) = validate_positive_f64("volume_ton", body.volume_ton, 1_000_000.0) {
        return map_err(e);
    }
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_multiline("alasan", a, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let jenis_str = format!("{:?}", body.jenis).to_ascii_uppercase();
    if let Some(sec) = live.secondary {
        return match sec
            .transaksi_stok_idempotent_tx(
                body.lot_id,
                &jenis_str,
                body.volume_ton,
                uid,
                alasan.as_deref(),
                idemp_key,
                Some(&p),
            )
            .await
        {
            Ok((saldo, replayed)) => (
                if replayed { StatusCode::OK } else { StatusCode::CREATED },
                Json(json!({ "code": "OK", "replayed": replayed, "data": { "saldo_ton": saldo } })),
            )
                .into_response(),
            Err(e) => map_err(e),
        };
    }
    let Some(ops) = live.ops_11_16 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    match ops
        .transaksi_stok_tx(body.lot_id, &jenis_str, body.volume_ton, uid, alasan.as_deref(), Some(&p))
        .await
    {
        Ok(saldo) => Json(json!({ "code": "OK", "data": { "saldo_ton": saldo } })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct PatchFasilitasReq {
    nama: Option<String>,
    kapasitas_ton: Option<i32>,
    suhu_target_c: Option<f64>,
    #[serde(alias = "batas_min_c")]
    suhu_min_c: Option<f64>,
    #[serde(alias = "batas_maks_c")]
    suhu_maks_c: Option<f64>,
    status: Option<String>,
}

async fn patch_fasilitas(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id_or_kode): Path<String>,
    LimitedJson(body): LimitedJson<PatchFasilitasReq>,
) -> Response {
    let Some(live) = deps.map(|Extension(d)| d) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let ops_ref = live.ops_11_16.clone();
    let uuid = if let Some(ref ops) = ops_ref {
        match ops.resolve_cold_storage_id(&id_or_kode).await {
            Ok(Some(u)) => u,
            Ok(None) => return ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
            Err(e) => return map_err(e),
        }
    } else {
        match Uuid::parse_str(&id_or_kode) {
            Ok(u) => u,
            Err(_) => return ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
        }
    };
    let Some(sec) = live.secondary else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    let nama = match body.nama.as_deref() {
        Some(n) if !n.trim().is_empty() => match validate_name("nama fasilitas", n, 150) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    if let Some(kap) = body.kapasitas_ton
        && let Err(e) = validate_bounded_int("kapasitas_ton", i64::from(kap), 1, 1_000_000)
    {
        return map_err(e);
    }
    for (f, val) in [
        ("suhu_target_c", body.suhu_target_c),
        ("suhu_min_c", body.suhu_min_c),
        ("suhu_maks_c", body.suhu_maks_c),
    ] {
        if let Some(t) = val
            && (!t.is_finite() || !(-60.0..=60.0).contains(&t))
        {
            return ApiError::new(ProblemCode::ValidationFailed, format!("{f} harus antara -60 dan 60 °C")).into_response();
        }
    }
    let status = match body.status.as_deref() {
        Some(s) if !s.trim().is_empty() => match validate_enum("status", s, &["AKTIF", "NONAKTIF", "PEMELIHARAAN", "GANGGUAN", "OPERASIONAL", "KRITIS"]) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec
        .update_cold_storage_fasilitas_tx(
            uuid,
            nama.as_deref(),
            body.kapasitas_ton,
            body.suhu_target_c,
            body.suhu_min_c,
            body.suhu_maks_c,
            status,
            p_ref,
        )
        .await
    {
        Ok(true) => {
            if let Some(ops) = ops_ref
                && let Ok(Some(detail)) = ops.get_cold_storage_detail(uuid).await
                && let Some(fas) = detail.get("fasilitas")
            {
                return Json(json!({ "code": "200", "message": "Fasilitas cold storage diperbarui", "data": fas })).into_response();
            }
            Json(json!({ "code": "200", "message": "Fasilitas cold storage diperbarui" })).into_response()
        }
        Ok(false) => ApiError::new(ProblemCode::NotFound, "fasilitas cold storage tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkCsReq {
    ids: Vec<Uuid>,
    status: String,
}

async fn bulk_cs(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkCsReq>,
) -> Response {
    let Some(sec) = deps.and_then(|Extension(d)| d.secondary) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter cold-storage belum di-wire").into_response();
    };
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Err(e) = validate_code("status", &body.status, 2, 32) {
        return map_err(e);
    }
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match sec.bulk_cold_storage_tx(&body.ids, &body.status, p_ref).await {
        Ok(affected) => Json(json!({ "code": "OK", "data": { "affected": affected } })).into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/cold-storage", get(list_cs))
        .route("/v1/cold-storage/bulk", post(bulk_cs))
        .route(
            "/v1/cold-storage/fasilitas/{id}",
            get(get_fasilitas_detail).patch(patch_fasilitas),
        )
        .route("/v1/cold-storage/telemetri", post(ingest_one))
        .route("/v1/cold-storage/telemetri/batch", post(ingest_batch))
        .route("/v1/cold-storage/transaksi", post(transaksi_stok))
}
