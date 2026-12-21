//! Policy briefs: list, detail, drafting from the data of a month, and the review steps.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::{Method, StatusCode};
use http_core::{DataEnv, LimitedJson, ProblemCode, RoutePolicy, RouteTable, map_kernel_error};
use kernel::{KernelError, Principal};
use policy_brief::{Konteks, PENYUSUN_LLM, PENYUSUN_TEMPLAT, periode, render, susun_templat};
use postgres_primary::{DrafBrief, PgOps1116};
use serde::Deserialize;
use serde_json::json;

use crate::live::G1LiveDeps;
use crate::umum::{galat, ok, pemanggil, tidak_siap};

const MAKS_BULK: usize = 200;

pub const POLICY_BRIEF_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/policy-brief", "brief.lihat", 64 * 1024, 10, "Daftar policy brief"),
    (Method::GET, "/v1/policy-brief/{id}", "brief.lihat", 64 * 1024, 10, "Isi, sitasi, dan versi satu brief"),
    (Method::POST, "/v1/policy-brief/generate", "brief.susun", 64 * 1024, 120, "Susun draf brief sebulan dari data"),
    (Method::POST, "/v1/policy-brief/bulk", "brief.susun|brief.setujui", 256 * 1024, 15, "Ajukan telaah atau setujui (izin per aksi)"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, body_limit, timeout, _) in POLICY_BRIEF_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.body_limit_bytes = *body_limit;
        policy.timeout = Duration::from_secs(*timeout);
        policy.required_permission = Some((*perm).to_string());
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

type Hasil<T> = Result<T, Box<Response>>;

fn gagal(e: KernelError) -> Box<Response> {
    Box::new(map_kernel_error(e))
}

fn ops(deps: Option<Extension<G1LiveDeps>>) -> Hasil<(G1LiveDeps, Arc<PgOps1116>)> {
    let Some(Extension(live)) = deps else { return Err(Box::new(tidak_siap("policy-brief"))) };
    match live.ops_11_16.clone() {
        Some(ops) => Ok((live, ops)),
        None => Err(Box::new(tidak_siap("policy-brief"))),
    }
}

async fn list_briefs(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let hasil = async { Ok(ok(ops(deps)?.1.brief_daftar().await.map_err(gagal)?)) };
    hasil.await.unwrap_or_else(|r: Box<Response>| *r)
}

async fn get_brief_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<String>) -> Response {
    let hasil = async {
        let brief = ops(deps)?.1.brief_detail(&id).await.map_err(gagal)?;
        Ok(brief.map_or_else(|| galat(ProblemCode::NotFound, "Policy brief tidak ditemukan"), ok))
    };
    hasil.await.unwrap_or_else(|r: Box<Response>| *r)
}

#[derive(Debug, Deserialize)]
struct GenerateReq {
    periode: String,
}

/// Every number in the draft comes from the database. Without a language model, or when its answer breaks the rules,
/// the template writes the sentences and the brief says so.
async fn generate_brief(
    env: Option<Extension<DataEnv>>,
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<GenerateReq>,
) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(principal)?;
        let Some(bulan) = periode(&body.periode) else {
            return Err(Box::new(galat(ProblemCode::ValidationFailed, "periode harus berformat YYYY-MM")));
        };
        let (live, ops) = ops(deps)?;
        if !ops.brief_dapat_disusun(bulan).await.map_err(gagal)? {
            return Err(Box::new(galat(ProblemCode::Conflict, "Brief untuk periode ini sudah diajukan atau disetujui")));
        }
        let tanpa_demo = env.is_some_and(|Extension(e)| e == DataEnv::Prod);
        let konteks = Konteks::bangun(bulan, &ops.brief_data(bulan, tanpa_demo).await.map_err(gagal)?);

        let mut catatan = None;
        let mut dari_llm = None;
        if let Some(claude) = &live.claude
            && let Some(jawaban) = claude.susun(&konteks).await
        {
            match jawaban.and_then(|h| render(&h.narasi, &konteks, PENYUSUN_LLM, None).map(|k| (h, k))) {
                Ok(h) => dari_llm = Some(h),
                Err(e) => {
                    tracing::warn!(error = %e, "narasi model tidak dapat dipakai, brief memakai templat");
                    catatan = Some("Narasi dari model AI tidak dapat dipakai; draf ini memakai templat.".to_string());
                }
            }
        }
        let simpan = match &dari_llm {
            Some((h, konten)) => {
                let llm = Some((h.model.as_str(), h.prompt_versi, h.prompt_hash.as_str()));
                ops.brief_simpan(DrafBrief { konteks: &konteks, konten, llm }, uid, &p).await
            }
            None => {
                let konten = render(&susun_templat(&konteks), &konteks, PENYUSUN_TEMPLAT, catatan)
                    .map_err(|e| Box::new(http_core::internal_error("policy-brief", e)))?;
                ops.brief_simpan(DrafBrief { konteks: &konteks, konten: &konten, llm: None }, uid, &p).await
            }
        };
        Ok((StatusCode::CREATED, ok(simpan.map_err(gagal)?)).into_response())
    };
    hasil.await.unwrap_or_else(|r| *r)
}

/// `ids` hold brief ids or their codes `PB-YYYY-MM`.
#[derive(Debug, Deserialize)]
struct BulkBriefReq {
    action: String,
    ids: Vec<String>,
}

async fn bulk_brief(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(mut req): LimitedJson<BulkBriefReq>,
) -> Response {
    let hasil = async {
        let (p, uid) = pemanggil(principal)?;
        let (setujui, izin) = match req.action.as_str() {
            "telaah" => (false, "brief.susun"),
            "setujui" => (true, "brief.setujui"),
            _ => return Err(Box::new(galat(ProblemCode::ValidationFailed, "action harus telaah atau setujui"))),
        };
        if !p.has_permission(izin) {
            return Err(Box::new(galat(ProblemCode::Forbidden, format!("memerlukan izin {izin}"))));
        }
        req.ids.sort();
        req.ids.dedup();
        if req.ids.is_empty() || req.ids.len() > MAKS_BULK {
            return Err(Box::new(galat(ProblemCode::ValidationFailed, format!("jumlah ids harus 1 hingga {MAKS_BULK}"))));
        }
        let berhasil = ops(deps)?.1.brief_pindah(&req.ids, setujui, uid, &p).await.map_err(gagal)?;
        Ok(ok(json!({ "berhasil": berhasil, "gagal": req.ids.len() - berhasil })))
    };
    hasil.await.unwrap_or_else(|r| *r)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/policy-brief", get(list_briefs))
        .route("/v1/policy-brief/generate", post(generate_brief))
        .route("/v1/policy-brief/bulk", post(bulk_brief))
        .route("/v1/policy-brief/{id}", get(get_brief_detail))
}
