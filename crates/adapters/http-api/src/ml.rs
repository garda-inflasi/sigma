//! ML integration HTTP routes (8 `/v1/ml/*` endpoints; ZERO MongoDB, PG hot serving + SSE).

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_core::Stream;
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
pub use redis_adapter::ML_JOBS_REDIS_CHANNEL;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::live::G1LiveDeps;
use crate::ml_client::WorkerRunError;

pub const ML_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, bool, &str)] = &[
    (Method::GET, "/v1/ml/cycles", "prediksi.lihat", 64 * 1024, 10, false, "Daftar siklus ML (Redis -> PG hot serving)"),
    (Method::GET, "/v1/ml/cycles/{cycle_id}", "prediksi.lihat", 64 * 1024, 10, false, "Detail siklus pipeline ML"),
    (Method::GET, "/v1/ml/freshness", "sumber.lihat", 64 * 1024, 10, false, "Kesegaran crawler & pipeline"),
    (Method::GET, "/v1/ml/jobs", "sumber.lihat", 64 * 1024, 10, false, "Daftar job crawler/pipeline"),
    (Method::GET, "/v1/ml/jobs/stream", "sumber.lihat", 64 * 1024, 0, true, "SSE stream progres job ML (tanpa timeout L3)"),
    (Method::GET, "/v1/ml/jobs/{id}", "sumber.lihat", 64 * 1024, 10, false, "Detail status job ML"),
    (Method::POST, "/v1/ml/crawler/run", "sumber.kelola", 64 * 1024, 15, false, "Trigger crawler eksternal (202)"),
    (Method::POST, "/v1/ml/pipeline/run", "model.kelola", 64 * 1024, 15, false, "Trigger pipeline mlv2:8092/run (202)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, is_streaming, _) in ML_ROUTE_SPECS {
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

async fn emit_ml_job_event(live: &G1LiveDeps, payload: &Value) {
    let Ok(raw) = serde_json::to_string(payload) else {
        return;
    };
    if let Some(ref r) = live.redis {
        let pubsub_up = r.is_pubsub_connected();
        if r.publish_event(ML_JOBS_REDIS_CHANNEL, &raw).await.is_ok() && pubsub_up {
            return;
        }
    }
    if let Some(ref tx) = live.ml_jobs_tx {
        let _ = tx.send(raw);
    }
}

/// Real streaming SSE handler for ML job progress backed by Redis Pub/Sub -> broadcast
/// with 15s keep-alive heartbeat fallback when Redis is down/quiet and immediate cleanup on
/// client disconnect.
async fn ml_jobs_stream(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(tx) = deps.and_then(|Extension(d)| d.ml_jobs_tx) else {
        let mut resp = Response::new(axum::body::Body::from(
            "event: heartbeat\ndata: {\"status\":\"connected\",\"backend\":\"postgres_redis_s3\"}\n\n",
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
                b"event: heartbeat\ndata: {\"status\":\"connected\",\"backend\":\"postgres_redis_s3\"}\n\n",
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
                    if out_tx.send(Ok(Bytes::from_static(b"event: heartbeat\ndata: {\"status\":\"ok\",\"backend\":\"postgres_redis_s3\"}\n\n"))).await.is_err() {
                        break;
                    }
                }
                msg = rx.recv() => {
                    match msg {
                        Ok(payload) => {
                            let frame = format!("event: ml_job\ndata: {payload}\n\n");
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

async fn list_cycles(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk ML belum di-wire").into_response();
    };
    match repo.list_ml_cycles(50).await {
        Ok(items) => {
            let total = items.len();
            Json(json!({
                "code": "OK",
                "data": {
                    "items": items,
                    "limit": 50,
                    "page": 1,
                    "tersedia": total > 0,
                    "total": total,
                }
            }))
            .into_response()
        }
        Err(e) => http_core::internal_error("ml", e),
    }
}

async fn get_cycle(deps: Option<Extension<G1LiveDeps>>, Path(cycle_id): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter ML belum di-wire").into_response();
    };
    match ops.get_ml_cycle_detail(&cycle_id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "siklus ML tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("ml", e),
    }
}

async fn list_freshness(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk ML belum di-wire").into_response();
    };
    let latest_cycle = repo.list_ml_cycles(1).await.ok().and_then(|v| v.into_iter().next());
    match repo.list_ml_freshness().await {
        Ok(sumber_data) => {
            let cycle_id = latest_cycle
                .as_ref()
                .and_then(|c| c.get("cycle_id").cloned())
                .unwrap_or(Value::Null);
            let cycle_ts = latest_cycle
                .as_ref()
                .and_then(|c| c.get("cycle_timestamp").cloned())
                .unwrap_or(Value::Null);
            let now_iso = chrono::Utc::now().to_rfc3339();
            let total = sumber_data.len();
            let (mut segar, mut basi, mut gagal, mut dilewati) = (0usize, 0usize, 0usize, 0usize);
            let sumber_rows: Vec<Value> = sumber_data
                .iter()
                .map(|row| {
                    let st = row
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_uppercase();
                    let kategori = match st.as_str() {
                        // An identical re-crawl confirms that the stored data is still current.
                        "BERHASIL" | "SEGAR" | "FRESH" | "OK" | "SKIPPED_DUPLICATE" => {
                            segar += 1;
                            "SEGAR"
                        }
                        "GAGAL" | "ERROR" => {
                            gagal += 1;
                            "GAGAL"
                        }
                        "DILEWATI" | "SKIP" | "SKIPPED" => {
                            dilewati += 1;
                            "DILEWATI"
                        }
                        _ => {
                            basi += 1;
                            "BASI"
                        }
                    };
                    let mut obj = row.clone();
                    if let Some(m) = obj.as_object_mut() {
                        m.entry("kategori".to_string())
                            .or_insert_with(|| Value::String(kategori.to_string()));
                        if !m.contains_key("sumber")
                            && let Some(c) = m.get("crawler").cloned()
                        {
                            m.insert("sumber".to_string(), c);
                        }
                    }
                    obj
                })
                .collect();
            Json(json!({
                "code": "OK",
                "data": {
                    "cycle_id": cycle_id,
                    "cycle_timestamp": cycle_ts,
                    "dihitung_pada": now_iso,
                    "ringkasan": {
                        "total": total,
                        "segar": segar,
                        "basi": basi,
                        "gagal": gagal,
                        "dilewati": dilewati,
                        "belum_ada_run_terjadwal": 0,
                    },
                    "siklus": latest_cycle,
                    "sinyal_sumber": [],
                    "backend": "postgres_redis_s3",
                    "sumber": sumber_rows,
                    "sumber_data": sumber_data,
                    "tersedia": total > 0,
                }
            }))
            .into_response()
        }
        Err(e) => http_core::internal_error("ml", e),
    }
}

/// Worker status for the jobs snapshot: the live control-plane state, or an idle placeholder when unreachable.
fn worker_state(live: Option<Value>, configured: bool, fallback: Value) -> Value {
    let reachable = live.is_some();
    let mut state = live.unwrap_or(fallback);
    if let Some(m) = state.as_object_mut() {
        m.insert("configured".into(), json!(configured));
        m.insert("reachable".into(), json!(reachable));
    }
    state
}

/// Snapshot shared by `GET /v1/ml/jobs` and the run triggers (the web replaces its cached snapshot with either).
async fn jobs_snapshot(live: &G1LiveDeps) -> Result<Value, Response> {
    let Some(ref ops) = live.ops_17_21 else {
        return Err(ApiError::new(ProblemCode::ServiceUnavailable, "adapter ML belum di-wire").into_response());
    };
    let jobs = ops.list_ml_jobs(50).await.map_err(|e| http_core::internal_error("ml", e))?;
    let (crawler_live, pipeline_live) = match live.ml_client {
        Some(ref c) => tokio::join!(c.worker_status(&c.crawler_url), c.worker_status(&c.control_url)),
        None => (None, None),
    };
    let configured = live.ml_client.is_some();
    let is_crawler = |j: &&Value| j.get("jenis").and_then(Value::as_str) == Some("CRAWLER");
    let is_running = |j: &Value| {
        matches!(j.get("status").and_then(Value::as_str), Some("BERJALAN" | "RUNNING" | "QUEUED"))
    };
    let crawler_running = jobs.iter().filter(is_crawler).any(is_running);
    let pipeline_running = jobs.iter().filter(|j| !is_crawler(j)).any(is_running);

    let mut crawler = worker_state(
        crawler_live,
        configured,
        json!({
            "berjalan": crawler_running,
            "tahap": if crawler_running { "BERJALAN" } else { "idle" },
            "progress_pct": 0,
            "durasi_ms": 0,
            "logs": [],
            "jadwal": {
                "harian": "Setiap hari 06:00 WIB",
                "lapangan": "Tiap 1 jam (xx:00 WIB)"
            },
            "slot_terakhir": { "harian": Value::Null, "lapangan": Value::Null }
        }),
    );
    crawler["hasil"] = jobs.iter().filter(is_crawler).take(20).cloned().collect();
    let pipeline = worker_state(
        pipeline_live,
        configured,
        json!({
            "berjalan": pipeline_running,
            "tahap": if pipeline_running { "BERJALAN" } else { "SIAGA" },
            "progress_pct": 0,
            "logs": [],
            "jadwal": { "interval_jam": 1 }
        }),
    );
    Ok(json!({
        "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "crawler": crawler,
        "pipeline": pipeline,
        // The crawler hands over to the ML worker itself, so there is no separate chain to track; reporting one
        // as active would hide the real progress of whichever worker is running.
        "chain": { "aktif": false, "tahap": "SIAGA", "progress_pct": 0, "logs": [] },
        "riwayat": jobs
    }))
}

async fn list_jobs(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter ML belum di-wire").into_response();
    };
    match jobs_snapshot(&live).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(resp) => resp,
    }
}

async fn get_job(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<String>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter ML belum di-wire").into_response();
    };
    match ops.get_ml_job_detail(&id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "job ML tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("ml", e),
    }
}

#[derive(Debug, Clone, Copy)]
enum Worker {
    Crawler,
    Pipeline,
}

/// Start a run on a worker control plane, then answer `202` with the fresh jobs snapshot.
async fn trigger_worker(deps: Option<Extension<G1LiveDeps>>, worker: Worker, body: Value) -> Response {
    let Some((live, client)) = deps.and_then(|Extension(d)| d.ml_client.clone().map(|c| (d, c))) else {
        return ApiError::new(
            ProblemCode::ServiceUnavailable,
            "control plane ML HTTP (ML_SERVICE_URL / ML_CONTROL_URL) belum dikonfigurasi",
        )
        .into_response();
    };
    let (target, label, base) = match worker {
        Worker::Crawler => ("crawler", "Crawler", &client.crawler_url),
        Worker::Pipeline => ("pipeline", "Pipeline ML", &client.control_url),
    };
    match client.worker_run(base, &body).await {
        Ok(detail) => {
            emit_ml_job_event(&live, &json!({ "target": target, "status": "QUEUED", "detail": detail })).await;
            match jobs_snapshot(&live).await {
                Ok(data) => {
                    (StatusCode::ACCEPTED, Json(json!({ "code": "ACCEPTED", "data": data }))).into_response()
                }
                Err(resp) => resp,
            }
        }
        Err(WorkerRunError::Busy) => ApiError::new(
            ProblemCode::Conflict,
            format!("{label} sedang berjalan. Tunggu sampai selesai."),
        )
        .into_response(),
        Err(WorkerRunError::Unavailable(e)) => {
            tracing::warn!(target_worker = target, error = %e, "control plane worker gagal dihubungi");
            ApiError::new(
                ProblemCode::ServiceUnavailable,
                format!("{label} tidak terjangkau. Coba lagi beberapa saat."),
            )
            .into_response()
        }
    }
}

/// Field prices are synced hourly by the crawler's scheduler; there is no adapter to crawl them on demand.
const NON_CRAWLABLE_SOURCE: &str = "LAPANGAN";
const MAX_CRAWL_SOURCES: usize = 20;

#[derive(Debug, Default, Deserialize)]
struct RunCrawlerReq {
    #[serde(default)]
    sumber: Option<Vec<String>>,
    #[serde(default)]
    gagal_saja: bool,
}

/// Body forwarded to the crawler's `POST /run`. No `sumber` means every active source.
fn crawler_run_body(req: RunCrawlerReq) -> Result<Value, String> {
    let requested = req.sumber.unwrap_or_default();
    if requested.len() > MAX_CRAWL_SOURCES {
        return Err(format!("jumlah sumber maksimal {MAX_CRAWL_SOURCES}"));
    }
    let mut sources = Vec::with_capacity(requested.len());
    for raw in &requested {
        let code = raw.trim().to_ascii_uppercase();
        if code.is_empty() || code.len() > 32 || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err("kode sumber tidak valid".into());
        }
        if code != NON_CRAWLABLE_SOURCE && !sources.contains(&code) {
            sources.push(code);
        }
    }
    // An empty list would tell the crawler to run everything, which is not what was asked for.
    if sources.is_empty() && !requested.is_empty() {
        return Err("Data LAPANGAN disinkronkan otomatis tiap jam dan tidak bisa di-crawl manual.".into());
    }
    let mut body = json!({ "gagal_saja": req.gagal_saja });
    if !sources.is_empty() {
        body["sumber"] = json!(sources);
    }
    Ok(body)
}

async fn run_crawler(deps: Option<Extension<G1LiveDeps>>, body: Bytes) -> Response {
    let req = if body.iter().all(u8::is_ascii_whitespace) {
        RunCrawlerReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(req) => req,
            Err(_) => return ApiError::new(ProblemCode::ValidationFailed, "badan JSON tidak valid").into_response(),
        }
    };
    match crawler_run_body(req) {
        Ok(body) => trigger_worker(deps, Worker::Crawler, body).await,
        Err(m) => ApiError::new(ProblemCode::ValidationFailed, m).into_response(),
    }
}

async fn run_pipeline(deps: Option<Extension<G1LiveDeps>>) -> Response {
    trigger_worker(deps, Worker::Pipeline, json!({})).await
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/ml/cycles", get(list_cycles))
        .route("/v1/ml/cycles/{cycle_id}", get(get_cycle))
        .route("/v1/ml/freshness", get(list_freshness))
        .route("/v1/ml/jobs", get(list_jobs))
        .route("/v1/ml/jobs/stream", get(ml_jobs_stream))
        .route("/v1/ml/jobs/{id}", get(get_job))
        .route("/v1/ml/crawler/run", post(run_crawler))
        .route("/v1/ml/pipeline/run", post(run_pipeline))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(sumber: Option<&[&str]>, gagal_saja: bool) -> Result<Value, String> {
        crawler_run_body(RunCrawlerReq {
            sumber: sumber.map(|l| l.iter().map(|s| (*s).to_string()).collect()),
            gagal_saja,
        })
    }

    #[test]
    fn crawler_body_forwards_the_requested_sources() {
        assert_eq!(body(None, false).unwrap(), json!({ "gagal_saja": false }));
        assert_eq!(
            body(Some(&["pihps", "BPS_TABLES", "PIHPS"]), true).unwrap(),
            json!({ "gagal_saja": true, "sumber": ["PIHPS", "BPS_TABLES"] })
        );
    }

    #[test]
    fn crawler_body_never_widens_to_all_sources() {
        assert_eq!(
            body(Some(&["LAPANGAN", "BMKG"]), false).unwrap(),
            json!({ "gagal_saja": false, "sumber": ["BMKG"] })
        );
        assert!(body(Some(&["LAPANGAN"]), false).is_err());
        assert!(body(Some(&[" "]), false).is_err());
        assert!(body(Some(&["../run"]), false).is_err());
        assert!(body(Some(&["A"; MAX_CRAWL_SOURCES + 1]), false).is_err());
    }
}
