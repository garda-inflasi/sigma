//! ML integration HTTP routes (9 `/v1/ml/*` endpoints; ZERO MongoDB, PG hot serving + SSE).

use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::NaiveDate;
use futures_core::Stream;
use http::{HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, ProblemCode, RoutePolicy, RouteTable};
use kernel::Principal;
use postgres_primary::PgMlTerbitOps;
use postgres_primary::riwayat_ops::FilterRiwayat;
pub use redis_adapter::ML_JOBS_REDIS_CHANNEL;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::live::G1LiveDeps;
use crate::ml_client::WorkerRunError;
use crate::ml_lampiran::{cycle_id_valid, kesegaran, siklus_json};

pub const ML_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, bool, &str)] = &[
    (Method::GET, "/v1/ml/cycles", "prediksi.lihat", 64 * 1024, 10, false, "Daftar siklus ML (Redis -> PG hot serving)"),
    (Method::GET, "/v1/ml/cycles/{cycle_id}", "prediksi.lihat", 64 * 1024, 10, false, "Detail siklus pipeline ML"),
    (Method::GET, "/v1/ml/riwayat", "sumber.lihat", 64 * 1024, 10, false, "Riwayat pelatihan ML dan crawl"),
    (Method::GET, "/v1/ml/freshness", "sumber.lihat", 64 * 1024, 10, false, "Kesegaran crawler & pipeline"),
    (Method::GET, "/v1/ml/jobs", "sumber.lihat", 64 * 1024, 10, false, "Daftar job crawler/pipeline"),
    (Method::GET, "/v1/ml/jobs/stream", "sumber.lihat", 64 * 1024, 0, true, "SSE stream progres job ML (tanpa timeout L3)"),
    (Method::GET, "/v1/ml/jobs/{id}", "sumber.lihat", 64 * 1024, 10, false, "Detail status job ML"),
    (Method::POST, "/v1/ml/crawler/run", "sumber.kelola|model.kelola", 64 * 1024, 15, false, "Trigger crawler eksternal (202)"),
    (Method::POST, "/v1/ml/pipeline/run", "model.kelola|sumber.kelola", 64 * 1024, 15, false, "Trigger pipeline mlv2:8092/run (202)"),
    (Method::GET, "/v1/ml/evaluasi/status", "prediksi.lihat", 64 * 1024, 10, false, "Keadaan perhitungan akurasi prediksi"),
    (Method::POST, "/v1/ml/evaluasi/run", "model.kelola|sumber.kelola", 64 * 1024, 15, false, "Hitung ulang akurasi prediksi (202)"),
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

#[derive(Debug, Default, Deserialize)]
struct SiklusQuery {
    page: Option<i64>,
    limit: Option<i64>,
    status: Option<String>,
}

const MAKS_SIKLUS: i64 = 100;
const STATUS_SIKLUS: &[&str] = &["BERJALAN", "BERHASIL", "SEBAGIAN", "GAGAL"];

fn terbit(deps: Option<&Extension<G1LiveDeps>>) -> Result<PgMlTerbitOps, Response> {
    deps.and_then(|Extension(d)| d.ops_11_16.as_ref()).map(|o| o.ml_terbit()).ok_or_else(|| {
        ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk ML belum di-wire")
            .into_response()
    })
}

fn boleh_lihat_sumber(principal: Option<&Extension<Principal>>) -> bool {
    principal.is_some_and(|Extension(p)| p.has_permission("sumber.lihat"))
}

async fn list_cycles(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Query(q): Query<SiklusQuery>,
) -> Response {
    let ops = match terbit(deps.as_ref()) {
        Ok(ops) => ops,
        Err(resp) => return resp,
    };
    let page = q.page.unwrap_or(1).max(1);
    let limit = q.limit.unwrap_or(20).clamp(1, MAKS_SIKLUS);
    let status: Vec<String> = q
        .status
        .iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    if let Some(asing) = status.iter().find(|s| !STATUS_SIKLUS.contains(&s.as_str())) {
        return ApiError::new(ProblemCode::ValidationFailed, format!("status siklus tidak dikenal: {asing}"))
            .into_response();
    }
    let filter = (!status.is_empty()).then_some(status.as_slice());
    match ops.daftar_siklus(filter, page, limit).await {
        Ok((items, total)) => {
            let dengan_kesegaran = boleh_lihat_sumber(principal.as_ref());
            let mut data = json!({
                "tersedia": total > 0,
                "items": items.iter().map(|s| siklus_json(s, dengan_kesegaran)).collect::<Vec<_>>(),
                "total": total,
                "page": page,
                "limit": limit,
            });
            if total == 0 {
                data["alasan"] = json!("BELUM_ADA_SIKLUS");
            }
            let mut resp = Json(json!({ "code": "OK", "data": data })).into_response();
            resp.headers_mut().insert("x-total-count", HeaderValue::from(total));
            resp
        }
        Err(e) => http_core::internal_error("ml", e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct RiwayatQuery {
    page: Option<i64>,
    limit: Option<i64>,
    jenis: Option<String>,
    status: Option<String>,
    pemicu: Option<String>,
    sumber: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
    cari: Option<String>,
}

/// Turn the query of `/v1/ml/riwayat` into filters; an unknown value is an error, not an empty list.
fn filter_riwayat(q: &RiwayatQuery) -> Result<FilterRiwayat, String> {
    let isi = |v: &Option<String>| v.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let daftar = |nama: &str, v: &Option<String>, sah: &[&str]| -> Result<Vec<String>, String> {
        let hasil: Vec<String> = v
            .iter()
            .flat_map(|s| s.split(','))
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect();
        match hasil.iter().find(|s| !sah.contains(&s.as_str())) {
            Some(asing) => Err(format!("{nama} tidak dikenal: {asing}")),
            None => Ok(hasil),
        }
    };
    let tanggal = |nama: &str, v: &Option<String>| match isi(v) {
        Some(s) => NaiveDate::parse_from_str(&s, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("{nama} harus berformat YYYY-MM-DD")),
        None => Ok(None),
    };
    let f = FilterRiwayat {
        jenis: daftar("jenis", &q.jenis, &["LATIH", "CRAWL"])?.into_iter().next(),
        status: daftar("status", &q.status, &["BERHASIL", "SEBAGIAN", "DILEWATI", "GAGAL", "BERJALAN"])?,
        pemicu: daftar("pemicu", &q.pemicu, &["JADWAL", "CRAWLER", "MANUAL", "BACKFILL", "TIDAK_TERCATAT"])?,
        sumber: isi(&q.sumber).map(|s| s.to_ascii_uppercase()),
        dari: tanggal("dari", &q.dari)?,
        sampai: tanggal("sampai", &q.sampai)?,
        cari: isi(&q.cari).map(|s| s.chars().take(100).collect()),
    };
    if f.dari.zip(f.sampai).is_some_and(|(a, b)| a > b) {
        return Err("dari tidak boleh sesudah sampai".into());
    }
    Ok(f)
}

async fn list_riwayat(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<RiwayatQuery>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16.map(|o| o.riwayat())) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter ML belum di-wire").into_response();
    };
    let filter = match filter_riwayat(&q) {
        Ok(f) => f,
        Err(pesan) => return ApiError::new(ProblemCode::ValidationFailed, pesan).into_response(),
    };
    let page = q.page.unwrap_or(1).clamp(1, 1_000_000);
    let limit = q.limit.unwrap_or(25).clamp(1, MAKS_SIKLUS);
    match ops.daftar(&filter, page, limit).await {
        Ok((items, total)) => Json(json!({
            "code": "OK",
            "data": { "items": items, "total": total, "page": page, "limit": limit },
        }))
        .into_response(),
        Err(e) => http_core::internal_error("ml", e),
    }
}

async fn get_cycle(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(cycle_id): Path<String>,
) -> Response {
    let ops = match terbit(deps.as_ref()) {
        Ok(ops) => ops,
        Err(resp) => return resp,
    };
    if !cycle_id_valid(&cycle_id) {
        return ApiError::new(ProblemCode::ValidationFailed, "cycle_id harus berformat C{YYYYMMDD}T{HH}Z")
            .into_response();
    }
    match ops.siklus(&cycle_id).await {
        Ok(Some(s)) => {
            let data = siklus_json(&s, boleh_lihat_sumber(principal.as_ref()));
            Json(json!({ "code": "OK", "data": data })).into_response()
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, "siklus ML tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("ml", e),
    }
}

async fn list_freshness(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let ops = match terbit(deps.as_ref()) {
        Ok(ops) => ops,
        Err(resp) => return resp,
    };
    match kesegaran(&ops).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("ml", e),
    }
}

/// Worker status for the jobs snapshot: the live control-plane state, or an idle placeholder when unreachable.
/// Unknown values are left out, and each schedule slot becomes `{ "terakhir": … }` as the web reads it.
fn worker_state(live: Option<Value>, configured: bool, fallback: Value) -> Value {
    let reachable = live.is_some();
    let mut state = live.unwrap_or(fallback);
    if let Some(m) = state.as_object_mut() {
        m.retain(|_, v| !v.is_null());
        if let Some(slots) = m.get_mut("slot_terakhir").and_then(Value::as_object_mut) {
            for v in slots.values_mut() {
                if v.is_string() {
                    *v = json!({ "terakhir": v });
                }
            }
            slots.retain(|_, v| v.is_object());
        }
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
                "harian": "Setiap hari 06:00 WIB, harga dan cuaca lagi 07:00–10:00 tiap jam",
                "sore": "SP2KP lagi 16:00 dan 18:00 WIB, saat harga hari itu terbit",
                "bulanan": "Tanggal 1–5 pukul 12:00, 15:00, 18:00 WIB sampai rilis BPS tersimpan; selebihnya 06:00",
                "tahunan": "06:00 dan 14:00 WIB sejak 1 Januari sampai rilis tahun itu tersimpan; selebihnya 06:00",
                "resmi": "Senin–Sabtu 08:00 WIB (DJPK)",
                "lapangan": "Tiap 1 jam (xx:00 WIB)"
            },
            "slot_terakhir": {}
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
        Err(e) => run_error(target, label, e),
    }
}

fn run_error(target: &str, label: &str, e: WorkerRunError) -> Response {
    match e {
        WorkerRunError::Busy => ApiError::new(
            ProblemCode::Conflict,
            format!("{label} sedang berjalan. Tunggu sampai selesai."),
        )
        .into_response(),
        WorkerRunError::Rejected(m) => ApiError::new(ProblemCode::ValidationFailed, m).into_response(),
        WorkerRunError::Unavailable(e) => {
            tracing::warn!(target_worker = target, error = %e, "control plane worker gagal dihubungi");
            ApiError::new(
                ProblemCode::ServiceUnavailable,
                format!("{label} tidak terjangkau. Coba lagi beberapa saat."),
            )
            .into_response()
        }
    }
}

/// What the page needs of the evaluation's control plane; the raw error stays in the worker's log.
fn evaluation_json(live: Option<&Value>) -> Value {
    let get = |k: &str| live.map_or(Value::Null, |v| v[k].clone());
    json!({
        "terjangkau": live.is_some(),
        "berjalan": get("berjalan") == true,
        "mulai": get("mulai"),
        "selesai": get("selesai"),
        "gagal": get("error").is_string(),
        "jam_wib": live.map_or(Value::Null, |v| v["jadwal"]["jam_wib"].clone()),
    })
}

/// Control plane of the evaluation, next to the one that trains.
fn evaluation_client(deps: Option<Extension<G1LiveDeps>>) -> Option<(std::sync::Arc<crate::ml_client::MlServiceClient>, String)> {
    let client = deps.and_then(|Extension(d)| d.ml_client)?;
    let base = format!("{}/evaluasi", client.control_url);
    Some((client, base))
}

async fn evaluation_status(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let live = match evaluation_client(deps) {
        Some((client, base)) => client.worker_status(&base).await,
        None => None,
    };
    Json(json!({ "code": "OK", "data": evaluation_json(live.as_ref()) })).into_response()
}

async fn run_evaluation(deps: Option<Extension<G1LiveDeps>>) -> Response {
    const LABEL: &str = "Evaluasi prediksi";
    let Some((client, base)) = evaluation_client(deps) else {
        return run_error("evaluasi", LABEL, WorkerRunError::Unavailable("belum dikonfigurasi".into()));
    };
    match client.worker_run(&base, &json!({})).await {
        Ok(state) => {
            let data = evaluation_json(Some(&state));
            (StatusCode::ACCEPTED, Json(json!({ "code": "ACCEPTED", "data": data }))).into_response()
        }
        Err(e) => run_error("evaluasi", LABEL, e),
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
    /// Store the data again as a new `FRESH` run, also when the source sends what is already stored.
    #[serde(default)]
    force: bool,
    /// `harian` (default: the rolling window) or `full_backfill` (whole history; superadmin only).
    #[serde(default)]
    mode: Option<String>,
    /// Range of a backfill; without `from` the crawler starts at the first year of the source.
    #[serde(default)]
    from: Option<chrono::NaiveDate>,
    #[serde(default)]
    to: Option<chrono::NaiveDate>,
}

const MODE_BACKFILL: &str = "full_backfill";
/// Only this role may start a backfill: it runs for hours against the servers of other institutions.
const PERAN_SUPERADMIN: &str = "ADMIN_SISTEM";

impl RunCrawlerReq {
    fn is_backfill(&self) -> bool {
        self.mode.as_deref().map(str::trim) == Some(MODE_BACKFILL)
    }
}

/// Body forwarded to the crawler's `POST /run`. No `sumber` means every active source.
fn crawler_run_body(req: RunCrawlerReq) -> Result<Value, String> {
    let backfill = req.is_backfill();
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
        body["sumber"] = json!(&sources);
    }
    if req.force {
        body["force"] = json!(true);
    }
    if backfill {
        if sources.is_empty() {
            return Err("backfill penuh wajib menyebut sumber".into());
        }
        if req.from.zip(req.to).is_some_and(|(from, to)| from > to) {
            return Err("`from` harus sebelum `to`".into());
        }
        body["mode"] = json!(MODE_BACKFILL);
        if let Some(from) = req.from {
            body["from"] = json!(from);
        }
        if let Some(to) = req.to {
            body["to"] = json!(to);
        }
    } else if !matches!(req.mode.as_deref().map(str::trim), None | Some("" | "harian")) {
        return Err("mode harus 'harian' atau 'full_backfill'".into());
    } else if req.from.is_some() || req.to.is_some() {
        return Err("`from` dan `to` hanya berlaku untuk mode full_backfill".into());
    }
    Ok(body)
}

async fn run_crawler(
    deps: Option<Extension<G1LiveDeps>>,
    caller: Option<Extension<kernel::Principal>>,
    body: Bytes,
) -> Response {
    let req = if body.iter().all(u8::is_ascii_whitespace) {
        RunCrawlerReq::default()
    } else {
        match serde_json::from_slice(&body) {
            Ok(req) => req,
            Err(_) => return ApiError::new(ProblemCode::ValidationFailed, "badan JSON tidak valid").into_response(),
        }
    };
    if req.is_backfill() && !caller.is_some_and(|Extension(p)| p.has_role(PERAN_SUPERADMIN)) {
        return ApiError::new(ProblemCode::Forbidden, "Backfill penuh hanya boleh dijalankan superadmin.")
            .into_response();
    }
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
        .route("/v1/ml/riwayat", get(list_riwayat))
        .route("/v1/ml/freshness", get(list_freshness))
        .route("/v1/ml/jobs", get(list_jobs))
        .route("/v1/ml/jobs/stream", get(ml_jobs_stream))
        .route("/v1/ml/jobs/{id}", get(get_job))
        .route("/v1/ml/crawler/run", post(run_crawler))
        .route("/v1/ml/pipeline/run", post(run_pipeline))
        .route("/v1/ml/evaluasi/status", get(evaluation_status))
        .route("/v1/ml/evaluasi/run", post(run_evaluation))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(sumber: Option<&[&str]>, gagal_saja: bool) -> Result<Value, String> {
        crawler_run_body(RunCrawlerReq {
            sumber: sumber.map(|l| l.iter().map(|s| (*s).to_string()).collect()),
            gagal_saja,
            ..Default::default()
        })
    }

    #[test]
    fn evaluation_state_hides_the_raw_error() {
        let v = evaluation_json(Some(&json!({
            "berjalan": false, "selesai": "2026-12-24T05:00:00Z", "error": "postgres://rahasia",
            "jadwal": { "jam_wib": ["11:30", "19:30"] }, "logs": ["rahasia"]
        })));
        assert_eq!((&v["gagal"], &v["terjangkau"], &v["jam_wib"][1]), (&json!(true), &json!(true), &json!("19:30")));
        assert!(!v.to_string().contains("rahasia"));
        assert_eq!(evaluation_json(None)["terjangkau"], false);
    }

    #[test]
    fn history_filters_accept_known_values_only() {
        let q = |f: fn(&mut RiwayatQuery)| {
            let mut q = RiwayatQuery::default();
            f(&mut q);
            filter_riwayat(&q)
        };
        let f = q(|q| {
            q.jenis = Some("latih".into());
            q.status = Some("gagal, berhasil".into());
            q.cari = Some("  ".into());
            q.dari = Some("2026-12-24".into());
            q.sampai = Some("2026-12-24".into());
        })
        .unwrap();
        assert_eq!((f.jenis.as_deref(), f.status.len(), f.cari), (Some("LATIH"), 2, None));
        assert!(q(|q| q.status = Some("ANEH".into())).is_err());
        assert!(q(|q| q.sampai = Some("24-12-2026".into())).is_err());
        assert!(q(|q| {
            q.dari = Some("2026-12-24".into());
            q.sampai = Some("2026-12-23".into());
        })
        .is_err());
    }

    #[test]
    fn crawler_body_forwards_force_only_when_asked() {
        let req = |raw: Value| crawler_run_body(serde_json::from_value(raw).unwrap()).unwrap();
        assert_eq!(req(json!({ "sumber": ["PIHPS"], "force": true })), json!({ "gagal_saja": false, "sumber": ["PIHPS"], "force": true }));
        assert_eq!(req(json!({ "force": false, "lanjut_ml": true })), json!({ "gagal_saja": false }));
    }

    #[test]
    fn backfill_names_its_sources_and_range() {
        let req = |raw: Value| crawler_run_body(serde_json::from_value(raw).unwrap());
        assert_eq!(
            req(json!({ "sumber": ["DJPK", "SP2KP"], "mode": "full_backfill", "from": "2011-01-01" })).unwrap(),
            json!({ "gagal_saja": false, "sumber": ["DJPK", "SP2KP"], "mode": "full_backfill", "from": "2011-01-01" })
        );
        for refused in [
            json!({ "mode": "full_backfill" }),
            json!({ "mode": "semua", "sumber": ["DJPK"] }),
            json!({ "sumber": ["DJPK"], "from": "2011-01-01" }),
            json!({ "sumber": ["DJPK"], "mode": "full_backfill", "from": "2026-01-01", "to": "2025-01-01" }),
        ] {
            assert!(req(refused.clone()).is_err(), "{refused}");
        }
    }

    #[tokio::test]
    async fn only_the_superadmin_starts_a_backfill() {
        let as_role = |role: &str| kernel::Principal {
            user_id: "u".into(),
            role: role.into(),
            permissions: vec!["sumber.kelola".into()],
            session_id: None,
            password_change_required: false,
            mfa_setup_required: false,
            impersonation: None,
            authenticated_at: chrono::Utc::now(),
        };
        let body = Bytes::from_static(br#"{"sumber":["SP2KP"],"mode":"full_backfill"}"#);
        let status = |p: Option<kernel::Principal>| run_crawler(None, p.map(Extension), body.clone());
        assert_eq!(status(None).await.status(), StatusCode::FORBIDDEN);
        assert_eq!(status(Some(as_role("MANAJER_DATA"))).await.status(), StatusCode::FORBIDDEN);
        // Allowed; only the worker is missing here.
        assert_eq!(status(Some(as_role(PERAN_SUPERADMIN))).await.status(), StatusCode::SERVICE_UNAVAILABLE);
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
    fn worker_state_leaves_out_unknown_values() {
        let live = json!({
            "berjalan": false, "job_id": null, "error": null,
            "slot_terakhir": { "harian": "2026-12-21", "lapangan": null },
        });
        assert_eq!(
            worker_state(Some(live), true, json!({})),
            json!({
                "berjalan": false, "configured": true, "reachable": true,
                "slot_terakhir": { "harian": { "terakhir": "2026-12-21" } },
            })
        );
        assert_eq!(worker_state(None, true, json!({ "logs": [] }))["reachable"], false);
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
