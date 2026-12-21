//! Early Warning System (EWS) HTTP routes (all 12 `/v1/ews*` endpoints live against PG,
//! including real streaming SSE `/v1/ews/stream` with broadcast fan-out & keep-alive heartbeat).

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use futures_core::Stream;
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{
    KernelError, MAX_BULK_ITEMS, Principal, normalize_multiline, validate_code, validate_safe_url,
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub use redis_adapter::EWS_REDIS_CHANNEL;

pub const EWS_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, bool, &str)] = &[
    (Method::GET, "/v1/ews", "ews.lihat", 64 * 1024, 10, false, "Daftar alert EWS"),
    (Method::GET, "/v1/ews/stream", "ews.lihat", 64 * 1024, 0, true, "SSE stream EWS real-time (tanpa timeout L3)"),
    (Method::GET, "/v1/ews/{id}", "ews.lihat", 64 * 1024, 10, false, "Detail alert EWS"),
    (Method::GET, "/v1/ews/{id}/riwayat", "ews.lihat", 64 * 1024, 10, false, "Riwayat status alert"),
    (Method::GET, "/v1/ews/aturan", "ews.lihat", 64 * 1024, 10, false, "Daftar aturan & ambang batas"),
    (Method::PUT, "/v1/ews/aturan/{id}", "ews.atur_ambang", 64 * 1024, 10, false, "Ubah ambang aturan EWS"),
    (Method::POST, "/v1/ews/evaluasi", "ews.atur_ambang", 64 * 1024, 15, false, "Evaluasi manual rule engine"),
    (Method::POST, "/v1/ews/bulk", "ews.akui", 256 * 1024, 15, false, "Akui/eskalasi alert massal"),
    (Method::GET, "/v1/ews/notifikasi/preferensi", "ews.akui", 64 * 1024, 10, false, "Ambil preferensi notifikasi"),
    (Method::PUT, "/v1/ews/notifikasi/preferensi", "ews.akui", 64 * 1024, 10, false, "Simpan preferensi notifikasi"),
    (Method::PUT, "/v1/ews/notifikasi/langganan-push", "ews.akui", 64 * 1024, 10, false, "Daftarkan langganan WebPush VAPID"),
    (Method::DELETE, "/v1/ews/notifikasi/langganan-push", "ews.akui", 64 * 1024, 10, false, "Hapus langganan WebPush"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, is_streaming, _) in EWS_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        policy.is_streaming = *is_streaming;
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

struct MpscSseStream(mpsc::Receiver<Result<Bytes, std::convert::Infallible>>);

impl Stream for MpscSseStream {
    type Item = Result<Bytes, std::convert::Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

/// Real streaming SSE handler bypassing L3 short timeout. Cleanly drops its broadcast
/// receiver and terminates its forwarding task as soon as the client disconnects.
async fn ews_stream_handler(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(tx) = deps.and_then(|Extension(d)| d.ews_tx) else {
        // Test/scaffold fallback: immediately emit valid SSE headers & heartbeat frame.
        let mut resp = Response::new(axum::body::Body::from(
            "event: heartbeat\ndata: {\"status\":\"scaffold\"}\n\n",
        ));
        *resp.status_mut() = StatusCode::OK;
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        resp.headers_mut()
            .insert("x-accel-buffering", HeaderValue::from_static("no"));
        return resp;
    };

    let mut rx = tx.subscribe();
    let (out_tx, out_rx) = mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);

    tokio::spawn(async move {
        if out_tx
            .send(Ok(Bytes::from_static(
                b"event: heartbeat\ndata: {\"status\":\"connected\"}\n\n",
            )))
            .await
            .is_err()
        {
            return;
        }
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        tick.tick().await;
        loop {
            tokio::select! {
                _ = out_tx.closed() => break,
                _ = tick.tick() => {
                    if out_tx.send(Ok(Bytes::from_static(b"event: heartbeat\ndata: {\"status\":\"ok\"}\n\n"))).await.is_err() {
                        break;
                    }
                }
                msg = rx.recv() => {
                    match msg {
                        Ok(payload) => {
                            let frame = format!("event: ews\ndata: {payload}\n\n");
                            if out_tx.send(Ok(Bytes::from(frame))).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    let mut resp = Response::new(axum::body::Body::from_stream(MpscSseStream(out_rx)));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp
}

/// Publish an EWS event across instances via Redis Pub/Sub when the subscriber bridge
/// is connected (single-delivery fan-out including self); otherwise fall back cleanly to
/// the local broadcast channel so single-instance / Redis-degraded mode still streams live.
async fn emit_ews_event(live: &G1LiveDeps, payload: &Value) {
    let Ok(raw) = serde_json::to_string(payload) else {
        return;
    };
    if let Some(ref r) = live.redis {
        let pubsub_up = r.is_pubsub_connected();
        if r.publish_event(EWS_REDIS_CHANNEL, &raw).await.is_ok() && pubsub_up {
            return;
        }
    }
    if let Some(ref tx) = live.ews_tx {
        let _ = tx.send(raw);
    }
}

#[derive(Debug, Default, Deserialize)]
struct EwsQuery {
    limit: Option<i64>,
}

async fn list_ews(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<EwsQuery>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk EWS belum di-wire").into_response();
    };
    let limit = q.limit.unwrap_or(200).clamp(1, 1000);
    match repo.list_ews(limit).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_ews_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    match ops.get_ews_detail(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "alert EWS tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_ews_riwayat(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<i64>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    match ops.get_ews_riwayat(id).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn list_aturan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    match ops.list_ews_aturan().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct UpdateAturanReq {
    ambang_waspada: f64,
    ambang_siaga: f64,
    ambang_kritis: f64,
    aktif: Option<bool>,
}

async fn update_aturan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<i64>,
    LimitedJson(body): LimitedJson<UpdateAturanReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    for (f, v) in [
        ("ambang_waspada", body.ambang_waspada),
        ("ambang_siaga", body.ambang_siaga),
        ("ambang_kritis", body.ambang_kritis),
    ] {
        if !v.is_finite() || !(-1_000_000.0..=1_000_000_000.0).contains(&v) {
            return ApiError::new(ProblemCode::ValidationFailed, format!("{f} harus berupa angka valid")).into_response();
        }
    }
    match ops
        .update_ews_aturan_tx(id, body.ambang_waspada, body.ambang_siaga, body.ambang_kritis, body.aktif, uid, Some(&p))
        .await
    {
        Ok(true) => Json(json!({ "code": "OK", "message": "Aturan EWS diperbarui" })).into_response(),
        Ok(false) => ApiError::new(ProblemCode::NotFound, "aturan EWS tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

async fn evaluasi_manual(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let Some(ref ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let aturan = match ops.list_ews_aturan().await {
        Ok(a) => a,
        Err(e) => return map_err(e),
    };
    let active_rules = aturan.iter().filter(|a| a["aktif"].as_bool() == Some(true)).count();
    let actor = principal.map(|Extension(p)| p.user_id).unwrap_or_default();
    let evt = json!({
        "tipe": "EVALUASI_MANUAL",
        "aturan_aktif": active_rules,
        "dipicu_oleh": actor,
    });
    emit_ews_event(&live, &evt).await;
    Json(json!({ "code": "OK", "data": evt })).into_response()
}

#[derive(Debug, Deserialize)]
struct BulkEwsReq {
    ids: Vec<i64>,
    aksi: String,
    catatan: Option<String>,
}

async fn bulk_ews(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkEwsReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let Some(ref ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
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
    let catatan = match body.catatan.as_deref() {
        Some(c) if !c.trim().is_empty() => match normalize_multiline("catatan", c, 1, 500, false) {
            Ok(v) => Some(v),
            Err(e) => return map_err(e),
        },
        _ => None,
    };
    match ops.bulk_ews_action(&body.ids, &body.aksi, uid, catatan.as_deref(), Some(&p)).await {
        Ok(updated) => {
            emit_ews_event(&live, &json!({ "tipe": body.aksi.to_ascii_uppercase(), "updated": updated })).await;
            Json(json!({ "code": "OK", "data": { "updated": updated } })).into_response()
        }
        Err(e) => map_err(e),
    }
}

async fn get_preferensi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let Some(ref ops) = live.ops_05_10 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let vapid_pub = live
        .webpush
        .as_ref()
        .and_then(|w| w.public_key())
        .unwrap_or("");
    match ops.get_ews_preferensi(uid).await {
        Ok(data) => Json(json!({
            "code": "OK",
            "data": data,
            "vapid_public_key": vapid_pub,
        }))
        .into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct PrefReq {
    kanal: String,
    severity_min: String,
    aktif: bool,
}

async fn put_preferensi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<PrefReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    match ops.upsert_ews_preferensi(uid, &body.kanal, &body.severity_min, body.aktif).await {
        Ok(()) => Json(json!({ "code": "OK", "message": "Preferensi notifikasi disimpan" })).into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct PushSubReq {
    endpoint: String,
    p256dh: String,
    auth: String,
}

async fn put_push(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<PushSubReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    let endpoint = match validate_safe_url("endpoint push", &body.endpoint, true) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    if body.p256dh.len() > 256 || body.auth.len() > 256 || body.p256dh.trim().is_empty() || body.auth.trim().is_empty() {
        return ApiError::new(ProblemCode::ValidationFailed, "kunci p256dh/auth WebPush tidak valid").into_response();
    }
    match ops.upsert_push_subscription(uid, &endpoint, body.p256dh.trim(), body.auth.trim()).await {
        Ok(()) => Json(json!({ "code": "OK", "message": "Langganan WebPush tersimpan" })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn delete_push(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_05_10) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter EWS belum di-wire").into_response();
    };
    match ops.delete_push_subscription(uid, None).await {
        Ok(deleted) => Json(json!({ "code": "OK", "data": { "deleted": deleted } })).into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/ews", get(list_ews))
        .route("/v1/ews/stream", get(ews_stream_handler))
        .route("/v1/ews/aturan", get(list_aturan))
        .route("/v1/ews/aturan/{id}", put(update_aturan))
        .route("/v1/ews/evaluasi", post(evaluasi_manual))
        .route("/v1/ews/bulk", post(bulk_ews))
        .route(
            "/v1/ews/notifikasi/preferensi",
            get(get_preferensi).put(put_preferensi),
        )
        .route(
            "/v1/ews/notifikasi/langganan-push",
            put(put_push).delete(delete_push),
        )
        .route("/v1/ews/{id}", get(get_ews_detail))
        .route("/v1/ews/{id}/riwayat", get(get_ews_riwayat))
}
