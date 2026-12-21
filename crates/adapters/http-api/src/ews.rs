//! Early Warning System (EWS) HTTP routes (all 12 `/v1/ews*` endpoints live against PG,
//! including real streaming SSE `/v1/ews/stream` with broadcast fan-out & keep-alive heartbeat).

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Extension, Path, Query};
use axum::response::Response;
use axum::routing::{get, post, put};
use chrono::Utc;
use ews::mesin::{AksiAlert, Ambang};
use futures_core::Stream;
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal, validate_safe_url};
use postgres_primary::{AturanUpdate, EwsFilter, HasilAturan, PgOps0510};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};
use uuid::Uuid;

use crate::live::G1LiveDeps;
use crate::umum::{BulkReq, Halaman, catatan_bersih, galat, ok, pemanggil, rujukan, teks, tidak_siap};

pub use redis_adapter::EWS_REDIS_CHANNEL;

const MAKS_BULK_EWS: usize = 500;
const TIDAK_DITEMUKAN: &str = "alert EWS tidak ditemukan";
/// Channels a user can set, in display order; `DASHBOARD` always shows everything and WhatsApp has no sender.
const KANAL_PENGGUNA: [&str; 2] = ["EMAIL", "PUSH"];
const KANAL_ATURAN: [&str; 4] = ["DASHBOARD", "PUSH", "EMAIL", "WHATSAPP"];
/// Changes replayed to a client that reconnects; older ones are in the list it reloads anyway.
const MAKS_ULANG: i64 = 100;

pub const EWS_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, bool, &str)] = &[
    (Method::GET, "/v1/ews", "ews.lihat", 64 * 1024, 10, false, "Daftar alert EWS"),
    (Method::GET, "/v1/ews/stream", "ews.lihat", 64 * 1024, 0, true, "SSE stream EWS real-time (tanpa timeout L3)"),
    (Method::GET, "/v1/ews/{id}", "ews.lihat", 64 * 1024, 10, false, "Detail alert EWS"),
    (Method::GET, "/v1/ews/{id}/riwayat", "ews.lihat", 64 * 1024, 10, false, "Riwayat status alert"),
    (Method::GET, "/v1/ews/aturan", "ews.lihat", 64 * 1024, 10, false, "Daftar aturan & ambang batas"),
    (Method::PUT, "/v1/ews/aturan/{id}", "ews.atur_ambang", 64 * 1024, 10, false, "Ubah ambang aturan EWS"),
    (Method::POST, "/v1/ews/evaluasi", "ews.atur_ambang", 64 * 1024, 60, false, "Evaluasi manual rule engine"),
    (Method::POST, "/v1/ews/bulk", "ews.akui|ews.eskalasi", 256 * 1024, 30, false, "Akui, eskalasi, selesaikan, atau abaikan alert"),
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

/// SSE frame of one message on the channel. Alert changes become event `alert` with the alert itself as data, which is
/// what the web listens for; their id lets a browser resume with `Last-Event-ID`. Anything else is an `ews` notice.
fn bingkai_sse(pesan: &str) -> String {
    let peristiwa: Option<(i64, Value)> = serde_json::from_str::<Value>(pesan).ok().and_then(|mut v| {
        let alert = v.get_mut("alert").filter(|a| a.is_object())?.take();
        Some((v["event_id"].as_i64()?, alert))
    });
    match peristiwa {
        Some((id, alert)) => format!("id: {id}\nevent: alert\ndata: {alert}\n\n"),
        None => format!("event: ews\ndata: {pesan}\n\n"),
    }
}

fn respons_sse(body: axum::body::Body) -> Response {
    let mut resp = Response::new(body);
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    h.insert("x-accel-buffering", HeaderValue::from_static("no"));
    resp
}

/// Live alert changes. The stream has no request timeout; its task and broadcast receiver end with the client.
async fn ews_stream_handler(deps: Option<Extension<G1LiveDeps>>, headers: HeaderMap) -> Response {
    let live = deps.map(|Extension(d)| d).unwrap_or_default();
    let Some(tx) = live.ews_tx else {
        return respons_sse(axum::body::Body::from("event: heartbeat\ndata: {\"status\":\"scaffold\"}\n\n"));
    };
    // Subscribe before reading the missed changes, so none falls between the two.
    let mut rx = tx.subscribe();
    let sejak = headers.get("last-event-id").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<i64>().ok());
    let terlewat = match (sejak, live.ops_05_10) {
        (Some(id), Some(ops)) => ops.event_ews_sejak(id, MAKS_ULANG).await.unwrap_or_default(),
        _ => Vec::new(),
    };
    let (out_tx, out_rx) = mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);

    tokio::spawn(async move {
        let kirim = async |bingkai: String| out_tx.send(Ok(Bytes::from(bingkai))).await.is_ok();
        if !kirim("event: heartbeat\ndata: {\"status\":\"connected\"}\n\n".into()).await {
            return;
        }
        for p in terlewat {
            if !kirim(bingkai_sse(&p.to_string())).await {
                return;
            }
        }
        let mut tick = tokio::time::interval(Duration::from_secs(15));
        tick.tick().await;
        loop {
            let bingkai = tokio::select! {
                _ = out_tx.closed() => break,
                _ = tick.tick() => "event: heartbeat\ndata: {\"status\":\"ok\"}\n\n".to_string(),
                msg = rx.recv() => match msg {
                    Ok(pesan) => bingkai_sse(&pesan),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
            };
            if !kirim(bingkai).await {
                break;
            }
        }
    });
    respons_sse(axum::body::Body::from_stream(MpscSseStream(out_rx)))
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
    page: Option<i64>,
    limit: Option<i64>,
    status: Option<String>,
    severity: Option<String>,
    jenis: Option<String>,
    wilayah: Option<String>,
}

fn ops(deps: Option<Extension<G1LiveDeps>>) -> Result<(G1LiveDeps, Arc<PgOps0510>), Box<Response>> {
    let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("EWS"))) };
    let Some(ops) = live.ops_05_10.clone() else { return Err(Box::new(tidak_siap("EWS"))) };
    Ok((live, ops))
}

async fn list_ews(deps: Option<Extension<G1LiveDeps>>, Query(q): Query<EwsQuery>) -> Response {
    let (_, ops) = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let hal = Halaman::baru(q.page, q.limit, 200, 1000);
    let filter = EwsFilter {
        status: teks(q.status),
        severity: teks(q.severity),
        jenis: teks(q.jenis),
        kabupaten_kode: teks(q.wilayah),
    };
    match ops.list_ews(&filter, hal.limit, hal.offset()).await {
        Ok((data, total)) => hal.jawab(data, total),
        Err(e) => map_err(e),
    }
}

async fn get_ews_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<String>) -> Response {
    let (ops, r) = match (ops(deps), rujukan(&id, TIDAK_DITEMUKAN)) {
        (Ok((_, ops)), Ok(r)) => (ops, r),
        (Err(r), _) | (_, Err(r)) => return *r,
    };
    match ops.get_ews_detail(&r).await {
        Ok(Some(data)) => ok(data),
        Ok(None) => galat(ProblemCode::NotFound, TIDAK_DITEMUKAN),
        Err(e) => map_err(e),
    }
}

async fn get_ews_riwayat(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<String>) -> Response {
    let (ops, r) = match (ops(deps), rujukan(&id, TIDAK_DITEMUKAN)) {
        (Ok((_, ops)), Ok(r)) => (ops, r),
        (Err(r), _) | (_, Err(r)) => return *r,
    };
    match ops.get_ews_riwayat(&r).await {
        Ok(Some(data)) => ok(data),
        Ok(None) => galat(ProblemCode::NotFound, TIDAK_DITEMUKAN),
        Err(e) => map_err(e),
    }
}

async fn list_aturan(deps: Option<Extension<G1LiveDeps>>) -> Response {
    match ops(deps) {
        Ok((_, ops)) => match ops.list_ews_aturan().await {
            Ok(data) => ok(data),
            Err(e) => map_err(e),
        },
        Err(r) => *r,
    }
}

#[derive(Debug, Deserialize)]
struct UpdateAturanReq {
    versi: i32,
    ambang_waspada: f64,
    ambang_siaga: f64,
    ambang_kritis: f64,
    jendela_hari: i32,
    cooldown_jam: i32,
    kanal: Vec<String>,
    aktif: bool,
    #[serde(default)]
    keterangan: String,
}

impl UpdateAturanReq {
    fn periksa(self) -> Result<AturanUpdate, KernelError> {
        let ambang = Ambang { waspada: self.ambang_waspada, siaga: self.ambang_siaga, kritis: self.ambang_kritis };
        if let Some(pesan) = ambang.galat() {
            return Err(KernelError::Validation(pesan.into()));
        }
        if !(1..=90).contains(&self.jendela_hari) {
            return Err(KernelError::Validation("jendela_hari harus 1 hingga 90".into()));
        }
        if !(0..=720).contains(&self.cooldown_jam) {
            return Err(KernelError::Validation("cooldown_jam harus 0 hingga 720".into()));
        }
        let mut kanal: Vec<String> = Vec::new();
        for k in self.kanal {
            if !KANAL_ATURAN.contains(&k.as_str()) {
                return Err(KernelError::Validation(format!("kanal {k} tidak dikenal")));
            }
            if !kanal.contains(&k) {
                kanal.push(k);
            }
        }
        if kanal.is_empty() {
            return Err(KernelError::Validation("minimal satu kanal harus dipilih".into()));
        }
        let keterangan = catatan_bersih("keterangan", Some(&self.keterangan), 1000)?.unwrap_or_default();
        Ok(AturanUpdate {
            versi: self.versi,
            ambang,
            jendela_hari: self.jendela_hari,
            cooldown_jam: self.cooldown_jam,
            kanal,
            aktif: self.aktif,
            keterangan,
        })
    }
}

async fn update_aturan(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
    LimitedJson(body): LimitedJson<UpdateAturanReq>,
) -> Response {
    const TIDAK_ADA: &str = "aturan EWS tidak ditemukan";
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (ops, r) = match (ops(deps), rujukan(&id, TIDAK_ADA)) {
        (Ok((_, ops)), Ok(r)) => (ops, r),
        (Err(r), _) | (_, Err(r)) => return *r,
    };
    let ubah = match body.periksa() {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    match ops.update_ews_aturan_tx(&r, &ubah, uid, Some(&p)).await {
        Ok(HasilAturan::Tersimpan(data)) => ok(data),
        Ok(HasilAturan::TidakAda) => galat(ProblemCode::NotFound, TIDAK_ADA),
        Ok(HasilAturan::VersiUsang) => {
            galat(ProblemCode::Conflict, "aturan sudah diubah pengguna lain; muat ulang lalu ulangi perubahan Anda")
        }
        Err(e) => map_err(e),
    }
}

/// Run the rule engine now, outside its schedule.
async fn evaluasi_manual(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let (_, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let (live, ops) = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let hasil = match ops.evaluasi_ews(Utc::now()).await {
        Ok(h) => h,
        Err(e) => return map_err(e),
    };
    for p in &hasil.peristiwa {
        emit_ews_event(&live, p).await;
    }
    let ringkasan = hasil.ringkasan();
    emit_ews_event(&live, &json!({ "tipe": "EVALUASI_MANUAL", "ringkasan": ringkasan, "dipicu_oleh": uid })).await;
    ok(ringkasan)
}

async fn bulk_ews(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(aksi) = AksiAlert::parse(&body.action) else {
        return galat(ProblemCode::ValidationFailed, "action harus akui, eskalasi, selesai, atau abaikan");
    };
    if !p.has_permission(aksi.izin()) {
        return galat(ProblemCode::Forbidden, format!("Anda tidak memiliki izin {}", aksi.izin()));
    }
    let ids = match body.daftar_id(MAKS_BULK_EWS) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let alasan = match catatan_bersih("alasan", body.alasan.as_deref(), 1000) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    if aksi == AksiAlert::Abaikan && alasan.as_deref().is_none_or(|v| v.chars().count() < 3) {
        return galat(ProblemCode::ValidationFailed, "alasan mengabaikan alert minimal 3 karakter");
    }
    let (live, ops) = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(sec) = live.secondary.clone() else { return tidak_siap("EWS") };
    let cakupan = match sec.load_cakupan_from_db(uid).await {
        Ok(c) => c,
        Err(e) => return map_err(e),
    };
    match ops.aksi_ews_tx(&ids, aksi, alasan.as_deref(), &cakupan, uid, Some(&p)).await {
        Ok(h) => {
            for p in &h.peristiwa {
                emit_ews_event(&live, p).await;
            }
            let mut data = json!({ "berhasil": h.berhasil, "gagal": h.gagal });
            if h.gagal > 0 {
                data["pesan"] = json!("Sebagian alert sudah ditindaklanjuti atau di luar wilayah Anda");
            }
            ok(data)
        }
        Err(e) => map_err(e),
    }
}

/// Both channels with their stored or default setting, and whether the server can really deliver on them.
async fn jawab_preferensi(live: &G1LiveDeps, ops: &PgOps0510, uid: Uuid) -> Response {
    let simpan = match ops.get_ews_preferensi(uid).await {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let push = live.webpush.as_ref().filter(|w| w.is_configured());
    let daftar: Vec<Value> = KANAL_PENGGUNA
        .iter()
        .map(|kanal| {
            let (severity_min, aktif) = simpan
                .iter()
                .find(|(k, _, _)| k == kanal)
                .map_or(("SIAGA", true), |(_, s, a)| (s.as_str(), *a));
            let tersedia = match *kanal {
                "PUSH" => push.is_some(),
                _ => live.email.as_ref().is_some_and(|e| e.is_smtp_enabled()),
            };
            json!({ "kanal": kanal, "severity_min": severity_min, "aktif": aktif, "tersedia": tersedia })
        })
        .collect();
    let kunci = push.and_then(|w| w.public_key()).unwrap_or_default();
    ok(json!({ "preferensi": daftar, "vapid_public_key": kunci }))
}

async fn get_preferensi(deps: Option<Extension<G1LiveDeps>>, principal: Option<Extension<Principal>>) -> Response {
    let (_, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match ops(deps) {
        Ok((live, ops)) => jawab_preferensi(&live, &ops, uid).await,
        Err(r) => *r,
    }
}

#[derive(Debug, Deserialize)]
struct PrefItem {
    kanal: String,
    severity_min: String,
    aktif: bool,
}

#[derive(Debug, Deserialize)]
struct PrefReq {
    preferensi: Vec<PrefItem>,
}

impl PrefReq {
    fn periksa(self) -> Result<Vec<(String, String, bool)>, KernelError> {
        if self.preferensi.is_empty() || self.preferensi.len() > KANAL_PENGGUNA.len() {
            return Err(KernelError::Validation("isi satu preferensi per kanal".into()));
        }
        self.preferensi
            .into_iter()
            .map(|p| {
                if !KANAL_PENGGUNA.contains(&p.kanal.as_str()) {
                    return Err(KernelError::Validation(format!("kanal {} tidak dapat diatur", p.kanal)));
                }
                if !["INFO", "WASPADA", "SIAGA", "KRITIS"].contains(&p.severity_min.as_str()) {
                    return Err(KernelError::Validation("severity_min tidak dikenal".into()));
                }
                Ok((p.kanal, p.severity_min, p.aktif))
            })
            .collect()
    }
}

async fn put_preferensi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<PrefReq>,
) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let prefs = match body.periksa() {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let (live, ops) = match ops(deps) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match ops.simpan_ews_preferensi_tx(uid, &prefs, Some(&p)).await {
        Ok(()) => jawab_preferensi(&live, &ops, uid).await,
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
    let (_, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let endpoint = match validate_safe_url("endpoint push", &body.endpoint, true) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let (p256dh, auth) = (body.p256dh.trim(), body.auth.trim());
    if p256dh.is_empty() || auth.is_empty() || p256dh.len() > 256 || auth.len() > 256 {
        return galat(ProblemCode::ValidationFailed, "kunci p256dh/auth WebPush tidak valid");
    }
    match ops(deps) {
        Ok((_, ops)) => match ops.upsert_push_subscription(uid, &endpoint, p256dh, auth).await {
            Ok(()) => ok(json!({ "ok": true })),
            Err(e) => map_err(e),
        },
        Err(r) => *r,
    }
}

#[derive(Debug, Deserialize)]
struct BatalPushReq {
    endpoint: String,
}

/// Remove this browser's subscription only; other devices of the user keep theirs.
async fn delete_push(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BatalPushReq>,
) -> Response {
    let (_, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match ops(deps) {
        Ok((_, ops)) => match ops.delete_push_subscription(uid, body.endpoint.trim()).await {
            Ok(true) => ok(json!({ "ok": true })),
            Ok(false) => galat(ProblemCode::NotFound, "langganan push tidak ditemukan"),
            Err(e) => map_err(e),
        },
        Err(r) => *r,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn aturan() -> UpdateAturanReq {
        serde_json::from_value(json!({
            "versi": 3, "ambang_waspada": 5, "ambang_siaga": 10, "ambang_kritis": 15, "jendela_hari": 7,
            "cooldown_jam": 24, "kanal": ["DASHBOARD", "PUSH", "PUSH"], "aktif": true, "keterangan": " Ambang awal "
        }))
        .unwrap()
    }

    #[test]
    fn rule_body_of_the_web_is_checked() {
        let u = aturan().periksa().unwrap();
        assert_eq!((u.versi, u.keterangan.as_str(), u.kanal), (3, "Ambang awal", vec!["DASHBOARD".into(), "PUSH".into()]));
        assert!(UpdateAturanReq { ambang_siaga: 20.0, ..aturan() }.periksa().is_err());
        assert!(UpdateAturanReq { jendela_hari: 0, ..aturan() }.periksa().is_err());
        assert!(UpdateAturanReq { kanal: vec!["SMS".into()], ..aturan() }.periksa().is_err());
        assert!(UpdateAturanReq { kanal: vec![], ..aturan() }.periksa().is_err());
    }

    #[test]
    fn alert_changes_become_alert_frames_with_an_id() {
        let pesan = json!({ "event_id": 9, "alert": { "id": "12", "severity": "KRITIS" } }).to_string();
        assert_eq!(bingkai_sse(&pesan), "id: 9\nevent: alert\ndata: {\"id\":\"12\",\"severity\":\"KRITIS\"}\n\n");
        assert_eq!(bingkai_sse(r#"{"tipe":"X"}"#), "event: ews\ndata: {\"tipe\":\"X\"}\n\n");
        assert!(bingkai_sse("bukan json").starts_with("event: ews\n"));
    }

    #[test]
    fn preferences_accept_only_known_channels_and_levels() {
        let req = |kanal: &str, min: &str| {
            serde_json::from_value::<PrefReq>(json!({ "preferensi": [{ "kanal": kanal, "severity_min": min, "aktif": true }] }))
                .unwrap()
                .periksa()
        };
        assert!(req("PUSH", "WASPADA").is_ok());
        assert!(req("WHATSAPP", "WASPADA").is_err());
        assert!(req("PUSH", "DARURAT").is_err());
    }
}
