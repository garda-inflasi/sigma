//! Prediction, XAI, model registry, and simulation HTTP routes (all 11 `/v1/prediksi*` live).

use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal};
use prediksi::{ProyeksiDasar, SimulasiInput, simulate_scenario};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const PREDIKSI_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/prediksi", "prediksi.lihat", 64 * 1024, 10, "Daftar prediksi & metrik akurasi"),
    (Method::GET, "/v1/prediksi/registri", "prediksi.lihat", 64 * 1024, 10, "Registri model ML"),
    (Method::GET, "/v1/prediksi/registri/{id}/promosi", "prediksi.lihat", 64 * 1024, 10, "Riwayat promosi model"),
    (Method::GET, "/v1/prediksi/ml", "prediksi.lihat", 64 * 1024, 10, "Status layanan ML"),
    (Method::GET, "/v1/prediksi/{kode}", "prediksi.lihat", 64 * 1024, 10, "Detail prediksi + XAI"),
    (Method::GET, "/v1/prediksi/{kode}/export", "prediksi.lihat", 64 * 1024, 15, "Ekspor hasil prediksi"),
    (Method::POST, "/v1/prediksi/simulasi", "prediksi.lihat", 64 * 1024, 10, "Simulasi skenario inflasi"),
    (Method::POST, "/v1/prediksi/latih", "model.kelola", 64 * 1024, 15, "Trigger pelatihan model (202)"),
    (Method::POST, "/v1/prediksi/segarkan", "model.kelola", 64 * 1024, 15, "Segarkan prediksi"),
    (Method::POST, "/v1/prediksi/evaluasi", "model.kelola", 64 * 1024, 15, "Trigger evaluasi model"),
    (Method::POST, "/v1/prediksi/registri/bulk", "model.kelola", 256 * 1024, 15, "Aksi massal registri (promosi/arsip)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in PREDIKSI_ROUTE_SPECS {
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

async fn list_prediksi(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk prediksi belum di-wire").into_response();
    };
    match repo.list_prediksi(100).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_registri(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk registri belum di-wire").into_response();
    };
    match repo.list_model_registry().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_promosi(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter prediksi belum di-wire").into_response();
    };
    match ops.list_model_promosi(id).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_ml_status(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter prediksi belum di-wire").into_response();
    };
    match ops.prediksi_ml_status().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct ProyeksiQuery {
    kabupaten: Option<String>,
    horizon: Option<i32>,
}

async fn get_prediksi_detail(
    deps: Option<Extension<G1LiveDeps>>,
    Path(kode): Path<String>,
    Query(q): Query<ProyeksiQuery>,
) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter prediksi belum di-wire").into_response();
    };
    let kab = q
        .kabupaten
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("1171");
    let horizon = q.horizon.unwrap_or(14).clamp(1, 90);
    match ops.get_prediksi_proyeksi(&kode, kab, horizon).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => match ops.get_prediksi_by_kode(&kode).await {
            Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
            Ok(None) => ApiError::new(ProblemCode::NotFound, "prediksi tidak ditemukan").into_response(),
            Err(e) => map_err(e),
        },
        Err(e) => map_err(e),
    }
}

async fn export_prediksi(deps: Option<Extension<G1LiveDeps>>, Path(kode): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter prediksi belum di-wire").into_response();
    };
    match ops.export_prediksi_csv(&kode).await {
        Ok(Some(csv)) => {
            let mut resp = Response::new(axum::body::Body::from(csv));
            *resp.status_mut() = StatusCode::OK;
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            resp.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"prediksi.csv\""),
            );
            resp
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, "prediksi tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct SimulasiReq {
    komoditas_kode: String,
    komoditas_nama: Option<String>,
    kabupaten_kode: Option<String>,
    horizon_hari: Option<i32>,
    harga_dasar: i64,
    nilai_proyeksi: Option<i64>,
    hujan_pct: f64,
    pasokan_pct: f64,
    subsidi_pct: f64,
}

async fn simulasi_handler(LimitedJson(body): LimitedJson<SimulasiReq>) -> Response {
    let nilai = body.nilai_proyeksi.unwrap_or(body.harga_dasar);
    let dasar = ProyeksiDasar {
        komoditas_kode: body.komoditas_kode.clone(),
        komoditas_nama: body.komoditas_nama.unwrap_or(body.komoditas_kode),
        kabupaten_kode: body.kabupaten_kode.unwrap_or_else(|| "1100".into()),
        horizon_hari: body.horizon_hari.unwrap_or(14),
        harga_dasar: body.harga_dasar,
        nilai,
        bawah: (nilai as f64 * 0.96).round() as i64,
        atas: (nilai as f64 * 1.04).round() as i64,
        model_versi: "v2-parity".into(),
        sumber_model: "SIMULASI".into(),
    };
    let input = SimulasiInput {
        hujan_pct: body.hujan_pct,
        pasokan_pct: body.pasokan_pct,
        subsidi_pct: body.subsidi_pct,
    };
    match simulate_scenario(&dasar, input) {
        Ok(res) => Json(json!({ "code": "OK", "data": res })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkRegistriReq {
    ids: Vec<i64>,
    #[serde(alias = "action")]
    status: String,
}

async fn bulk_registri(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkRegistriReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter prediksi belum di-wire").into_response();
    };
    let raw_status = body.status.trim().to_ascii_uppercase();
    let mapped_status = match raw_status.as_str() {
        "PROMOSI" | "PRODUKSI" => "PRODUKSI",
        "ARSIP" => "ARSIP",
        "KANDIDAT" => "KANDIDAT",
        other => other,
    };
    match ops.bulk_model_registry(&body.ids, mapped_status, uid, Some(&p)).await {
        Ok(updated) => {
            let gagal = (body.ids.len() as u64).saturating_sub(updated);
            Json(json!({ "code": "200", "data": { "berhasil": updated, "gagal": gagal, "updated": updated } })).into_response()
        }
        Err(e) => map_err(e),
    }
}

async fn trigger_ml_action(
    deps: Option<Extension<G1LiveDeps>>,
    path: &'static str,
    body: serde_json::Value,
    ok_status: StatusCode,
) -> Response {
    let Some(client) = deps.and_then(|Extension(d)| d.ml_client) else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "layanan ML HTTP (ML_SERVICE_URL) belum dikonfigurasi",
        )
        .into_response();
    };
    match client
        .trigger_post(false, path, &body, Duration::from_secs(10))
        .await
    {
        Ok(data) => (
            ok_status,
            Json(json!({ "code": ok_status.as_u16().to_string(), "data": data })),
        )
            .into_response(),
        Err(e) => ApiError::new(ProblemCode::ServiceUnavailable, e.to_string()).into_response(),
    }
}

async fn latih_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    body: axum::body::Bytes,
) -> Response {
    let parsed: Option<serde_json::Value> = if body.is_empty() {
        None
    } else {
        serde_json::from_slice(&body).ok()
    };
    let komoditas_kode = parsed
        .as_ref()
        .and_then(|v| v.get("komoditas_kode"))
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("CBM-KRT")
        .to_string();
    let payload = match parsed {
        Some(v) if v.get("seri").is_some() => v,
        Some(v) => {
            let horizon = v
                .get("horizon")
                .cloned()
                .unwrap_or_else(|| json!([7, 14, 30]));
            // Provide a valid minimal series matching `ml-http`'s `TrainRequest` schema
            // when caller only supplies `{ komoditas_kode }`.
            let today = chrono::Utc::now().date_naive();
            let titik: Vec<serde_json::Value> = (0..35)
                .rev()
                .map(|d| {
                    let tgl = (today - chrono::TimeDelta::days(d)).to_string();
                    json!({ "tanggal": tgl, "nilai": 14000.0 + (d % 5) as f64 * 100.0 })
                })
                .collect();
            json!({
                "komoditas_kode": komoditas_kode,
                "horizon": horizon,
                "seri": [{ "id": "1171", "titik": titik }],
            })
        }
        None => {
            let today = chrono::Utc::now().date_naive();
            let titik: Vec<serde_json::Value> = (0..35)
                .rev()
                .map(|d| {
                    let tgl = (today - chrono::TimeDelta::days(d)).to_string();
                    json!({ "tanggal": tgl, "nilai": 14000.0 + (d % 5) as f64 * 100.0 })
                })
                .collect();
            json!({
                "komoditas_kode": komoditas_kode,
                "horizon": [7, 14, 30],
                "seri": [{ "id": "1171", "titik": titik }],
            })
        }
    };

    // Call mlv2 strictly OUTSIDE any database transaction.
    // On failure, return 503 immediately — zero orphan `KANDIDAT` rows are written.
    let Some(Extension(live)) = deps else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "layanan ML HTTP (ML_SERVICE_URL) belum dikonfigurasi",
        )
        .into_response();
    };
    let Some(client) = live.ml_client else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "layanan ML HTTP (ML_SERVICE_URL) belum dikonfigurasi",
        )
        .into_response();
    };
    let ml_data = match client
        .trigger_post(false, "/train", &payload, Duration::from_secs(10))
        .await
    {
        Ok(data) => data,
        Err(e) => return ApiError::new(ProblemCode::ServiceUnavailable, e.to_string()).into_response(),
    };

    let mut out = ml_data.clone();
    if let Some(ops) = live.ops_11_16 {
        let p_ref = principal.as_ref().map(|Extension(p)| p);
        let actor_uid = p_ref.and_then(|p| Uuid::parse_str(&p.user_id).ok());
        let versi = ml_data
            .get("versi")
            .or_else(|| ml_data.get("version"))
            .or_else(|| ml_data.get("run_id"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("v2-{}", chrono::Utc::now().timestamp_millis()));
        let mape = ml_data
            .get("mape")
            .or_else(|| ml_data.pointer("/metrics/mape"))
            .and_then(serde_json::Value::as_f64)
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(0.0);
        let drift = ml_data
            .get("drift")
            .or_else(|| ml_data.pointer("/metrics/drift"))
            .and_then(serde_json::Value::as_f64)
            .filter(|d| d.is_finite())
            .unwrap_or(0.0);
        let algorithm = ml_data
            .get("algorithm")
            .or_else(|| ml_data.get("model"))
            .and_then(|v| v.as_str())
            .unwrap_or("mlv2-rust");
        match ops
            .insert_model_registry_candidate_tx(
                &komoditas_kode,
                &versi,
                mape,
                drift,
                algorithm,
                actor_uid,
                p_ref,
            )
            .await
        {
            Ok((id, kode)) => {
                if let Some(obj) = out.as_object_mut() {
                    obj.insert("registry_id".into(), json!(id.to_string()));
                    obj.insert("registry_kode".into(), json!(kode));
                    obj.insert("status".into(), json!("KANDIDAT"));
                }
            }
            Err(e) => {
                tracing::error!(error = %e, komoditas = %komoditas_kode, "gagal menyimpan KANDIDAT model_registry");
                return map_err(e);
            }
        }
    } else {
        tracing::warn!("ops_11_16 belum di-wire; hasil /train tidak dipersist ke model_registry");
    }

    (
        StatusCode::CREATED,
        Json(json!({ "code": "201", "data": out })),
    )
        .into_response()
}

async fn segarkan_handler(deps: Option<Extension<G1LiveDeps>>) -> Response {
    trigger_ml_action(deps, "/refresh", json!({ "source": "apiv2" }), StatusCode::ACCEPTED).await
}

async fn evaluasi_handler(deps: Option<Extension<G1LiveDeps>>) -> Response {
    trigger_ml_action(deps, "/evaluate", json!({ "source": "apiv2" }), StatusCode::ACCEPTED).await
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/prediksi", get(list_prediksi))
        .route("/v1/prediksi/registri", get(list_registri))
        .route("/v1/prediksi/registri/bulk", post(bulk_registri))
        .route("/v1/prediksi/registri/{id}/promosi", get(list_promosi))
        .route("/v1/prediksi/ml", get(get_ml_status))
        .route("/v1/prediksi/simulasi", post(simulasi_handler))
        .route("/v1/prediksi/latih", post(latih_handler))
        .route("/v1/prediksi/segarkan", post(segarkan_handler))
        .route("/v1/prediksi/evaluasi", post(evaluasi_handler))
        .route("/v1/prediksi/{kode}", get(get_prediksi_detail))
        .route("/v1/prediksi/{kode}/export", get(export_prediksi))
}
