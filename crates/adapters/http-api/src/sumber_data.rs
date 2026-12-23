//! `/v1/sumber-data*`: the source catalogue with its health, runs and the medallion layers.
//!
//! Sources are fetched by the crawler, so "run now" goes to its control plane and a run in progress is read from there.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Extension, Path, Query};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{Method, StatusCode};
use http_core::{LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, Principal};
use postgres_primary::{AksiSumber, PgOps0510, SumberJalan};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::ml_client::WorkerRunError;
use crate::umum::{galat, ok, pemanggil, tidak_siap};

/// Sources of one bulk action.
const MAKS_BULK: usize = 100;

pub const SUMBER_DATA_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/sumber-data", "sumber.lihat", 64 * 1024, 10, "Daftar katalog sumber data"),
    (Method::GET, "/v1/sumber-data/pipeline", "sumber.lihat", 64 * 1024, 10, "Status pipeline medallion"),
    (Method::GET, "/v1/sumber-data/{id}", "sumber.lihat", 64 * 1024, 10, "Detail konfigurasi sumber (tanpa secret)"),
    (Method::GET, "/v1/sumber-data/{id}/eksekusi", "sumber.lihat", 64 * 1024, 10, "Riwayat eksekusi sumber"),
    (Method::GET, "/v1/sumber-data/{id}/sampel", "sumber.lihat", 64 * 1024, 10, "Sampel data mentah (bronze)"),
    (Method::POST, "/v1/sumber-data/bulk", "sumber.kelola", 256 * 1024, 15, "Aksi massal sumber data"),
    (Method::POST, "/v1/sumber-data/{id}/jalankan", "sumber.kelola", 64 * 1024, 15, "Picu run ingestion asinkron (202)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in SUMBER_DATA_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

type Deps = Option<Extension<G1LiveDeps>>;

fn map_err(e: KernelError) -> Response {
    match e {
        KernelError::Validation(m) => galat(ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => galat(ProblemCode::NotFound, m),
        other => http_core::internal_error("sumber-data", other),
    }
}

fn siapkan(deps: Deps) -> Result<(G1LiveDeps, Arc<PgOps0510>), Box<Response>> {
    deps.and_then(|Extension(d)| d.ops_05_10.clone().map(|o| (d, o))).ok_or_else(|| Box::new(tidak_siap("sumber-data")))
}

async fn cari(ops: &PgOps0510, id: &str) -> Result<SumberJalan, Box<Response>> {
    match ops.sumber_jalan(id).await {
        Ok(Some(s)) => Ok(s),
        Ok(None) => Err(Box::new(galat(ProblemCode::NotFound, "Sumber data tidak ditemukan"))),
        Err(e) => Err(Box::new(map_err(e))),
    }
}

/// The crawler's current run as an `EksekusiResponse`, when it includes one of `sumber_crawl`.
fn eksekusi_berjalan(state: &Value, sumber_crawl: &[String]) -> Option<Value> {
    let ikut = state["sumber"].as_array()?.iter().any(|s| sumber_crawl.iter().any(|k| s == k.as_str()));
    let id = state["job_id"].as_str()?;
    (state["berjalan"] == json!(true) && ikut).then(|| {
        let hasil: Vec<&Value> = state["hasil"].as_array().into_iter().flatten().collect();
        let milik = |h: &&&Value| sumber_crawl.iter().any(|k| h["sumber"] == k.as_str());
        json!({
            "id": id, "pemicu": "MANUAL", "status": "BERJALAN",
            "mulai": state["mulai"], "selesai": null, "durasi_ms": null, "latensi_ms": null,
            "dokumen": hasil.iter().filter(milik).count(),
            "baris_diambil": hasil.iter().filter(milik).filter_map(|h| h["jumlah_baru"].as_i64()).sum::<i64>(),
            "baris_ditolak": 0, "galat": null, "ringkasan": {}
        })
    })
}

async fn list_sumber(deps: Deps) -> Response {
    let (_, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    ops.list_sumber().await.map_or_else(map_err, ok)
}

async fn pipeline_status(deps: Deps) -> Response {
    let (_, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    ops.pipeline_sumber().await.map_or_else(map_err, ok)
}

async fn get_sumber_detail(deps: Deps, Path(id): Path<String>) -> Response {
    let (_, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    match ops.get_sumber(&id).await {
        Ok(Some(data)) => ok(data),
        Ok(None) => galat(ProblemCode::NotFound, "Sumber data tidak ditemukan"),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct LimitQuery {
    limit: Option<i64>,
}

async fn list_eksekusi(deps: Deps, Path(id): Path<String>, Query(q): Query<LimitQuery>) -> Response {
    let (live, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let sumber = match cari(&ops, &id).await {
        Ok(s) => s,
        Err(resp) => return *resp,
    };
    let berjalan = match &live.ml_client {
        Some(c) if !sumber.sumber_crawl.is_empty() => {
            c.worker_status(&c.crawler_url).await.and_then(|st| eksekusi_berjalan(&st, &sumber.sumber_crawl))
        }
        _ => None,
    };
    match ops.list_eksekusi_sumber(sumber.id, q.limit.unwrap_or(20).clamp(1, 100)).await {
        Ok(mut data) => {
            if let Some(b) = berjalan {
                // Datasets already finished in this run are recorded too; the run itself stands for them.
                let mulai = waktu(&b["mulai"]);
                data.retain(|e| waktu(&e["mulai"]) < mulai);
                data.insert(0, b);
            }
            ok(data)
        }
        Err(e) => map_err(e),
    }
}

fn waktu(v: &Value) -> Option<chrono::DateTime<chrono::Utc>> {
    v.as_str()?.parse().ok()
}

async fn list_sampel(deps: Deps, Path(id): Path<String>, Query(q): Query<LimitQuery>) -> Response {
    let (_, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let sumber = match cari(&ops, &id).await {
        Ok(s) => s,
        Err(resp) => return *resp,
    };
    ops.list_sampel_sumber(sumber.id, q.limit.unwrap_or(5).clamp(1, 50)).await.map_or_else(map_err, ok)
}

#[derive(Debug, Deserialize)]
struct BulkSumberReq {
    #[serde(alias = "aksi")]
    action: String,
    ids: Vec<String>,
}

async fn bulk_sumber(
    deps: Deps,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkSumberReq>,
) -> Response {
    let aksi = match body.action.as_str() {
        "jeda" => AksiSumber::Jeda,
        "lanjutkan" => AksiSumber::Lanjutkan,
        _ => return galat(ProblemCode::ValidationFailed, "aksi harus jeda atau lanjutkan"),
    };
    if body.ids.is_empty() || body.ids.len() > MAKS_BULK || body.ids.iter().any(|i| i.trim().is_empty() || i.len() > 64) {
        return galat(ProblemCode::ValidationFailed, format!("ids harus berisi 1 hingga {MAKS_BULK} sumber"));
    }
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let (_, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    match ops.bulk_sumber_tx(&body.ids, aksi, uid, Some(&p)).await {
        Ok((berhasil, gagal)) => ok(json!({ "berhasil": berhasil, "gagal": gagal })),
        Err(e) => map_err(e),
    }
}

async fn jalankan_sumber(deps: Deps, principal: Option<Extension<Principal>>, Path(id): Path<String>) -> Response {
    let (p, uid) = match pemanggil(principal) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let (live, ops) = match siapkan(deps) {
        Ok(v) => v,
        Err(resp) => return *resp,
    };
    let sumber = match cari(&ops, &id).await {
        Ok(s) => s,
        Err(resp) => return *resp,
    };
    if sumber.sumber_crawl.is_empty() {
        return galat(ProblemCode::Conflict, "Sumber ini belum memiliki konektor.");
    }
    if sumber.dijeda {
        return galat(ProblemCode::Conflict, "Sumber dijeda. Lanjutkan lebih dulu.");
    }
    let Some(client) = &live.ml_client else {
        return tidak_siap("crawler (CRAWLER_CONTROL_URL)");
    };
    let hasil = client
        .worker_run(&client.crawler_url, &json!({ "sumber": sumber.sumber_crawl, "gagal_saja": false }))
        .await;
    let (galat_run, resp) = match hasil {
        Ok(detail) => {
            let eksekusi = eksekusi_berjalan(&detail["state"], &sumber.sumber_crawl);
            (None, (StatusCode::ACCEPTED, Json(json!({ "code": "ACCEPTED", "data": eksekusi }))).into_response())
        }
        Err(WorkerRunError::Busy) => {
            let pesan = "Crawler sedang berjalan. Tunggu sampai selesai.";
            (Some(pesan.to_string()), galat(ProblemCode::Conflict, pesan))
        }
        Err(WorkerRunError::Rejected(pesan)) => {
            let resp = galat(ProblemCode::ValidationFailed, pesan.clone());
            (Some(pesan), resp)
        }
        Err(WorkerRunError::Unavailable(e)) => {
            tracing::warn!(sumber = %sumber.kode, error = %e, "crawler gagal dihubungi");
            let pesan = "Crawler tidak terjangkau. Coba lagi beberapa saat.";
            (Some(pesan.to_string()), galat(ProblemCode::ServiceUnavailable, pesan))
        }
    };
    // The crawl has already started, so a failed audit write must not be reported as a failed run.
    if let Err(e) = ops.catat_jalankan_sumber(&sumber, galat_run.as_deref(), uid, Some(&p)).await {
        tracing::error!(sumber = %sumber.kode, error = %e, "gagal mencatat audit jalankan sumber");
    }
    resp
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/sumber-data", get(list_sumber))
        .route("/v1/sumber-data/pipeline", get(pipeline_status))
        .route("/v1/sumber-data/bulk", post(bulk_sumber))
        .route("/v1/sumber-data/{id}", get(get_sumber_detail))
        .route("/v1/sumber-data/{id}/eksekusi", get(list_eksekusi))
        .route("/v1/sumber-data/{id}/sampel", get(list_sampel))
        .route("/v1/sumber-data/{id}/jalankan", post(jalankan_sumber))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_run_that_includes_the_source_is_shown_as_running() {
        let state = json!({
            "berjalan": true, "job_id": "manual-1", "mulai": "2026-12-21T01:00:00Z", "sumber": ["PIHPS", "BMKG"],
            "hasil": [{ "sumber": "PIHPS", "jumlah_baru": 120 }, { "sumber": "BMKG", "jumlah_baru": 7 }]
        });
        let e = eksekusi_berjalan(&state, &["PIHPS".into()]).unwrap();
        assert_eq!((&e["status"], &e["baris_diambil"], &e["dokumen"]), (&json!("BERJALAN"), &json!(120), &json!(1)));
        assert!(eksekusi_berjalan(&state, &["DJPK".into()]).is_none());
        let mut selesai = state;
        selesai["berjalan"] = json!(false);
        assert!(eksekusi_berjalan(&selesai, &["PIHPS".into()]).is_none());
    }
}
