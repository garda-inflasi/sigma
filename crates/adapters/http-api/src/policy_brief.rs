//! Policy Brief HTTP routes (all 4 `/v1/policy-brief*` endpoints live against PG,
//! generating deterministic template drafts outside DB transactions when Claude API is off).

use std::time::Duration;

use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use http::{Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use kernel::{KernelError, MAX_BULK_ITEMS, Principal, normalize_single_line, validate_code};
use policy_brief::{BriefFacts, generate_template_fallback};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const POLICY_BRIEF_ROUTE_SPECS: &[(Method, &str, &str, usize, u64, &str)] = &[
    (Method::GET, "/v1/policy-brief", "brief.lihat", 64 * 1024, 10, "Daftar policy brief"),
    (Method::GET, "/v1/policy-brief/{id}", "brief.lihat", 64 * 1024, 10, "Detail policy brief"),
    (Method::POST, "/v1/policy-brief/generate", "brief.susun", 64 * 1024, 45, "Generate brief via Claude API / template fallback"),
    (Method::POST, "/v1/policy-brief/bulk", "brief.susun", 256 * 1024, 15, "Aksi massal policy brief (cek izin per aksi)"),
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

fn map_err(e: KernelError) -> Response {
    http_core::map_kernel_error(e)
}

async fn list_briefs(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk policy-brief belum di-wire").into_response();
    };
    match repo.list_policy_brief(50).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_err(e),
    }
}

async fn get_brief_detail(deps: Option<Extension<G1LiveDeps>>, Path(id): Path<Uuid>) -> Response {
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter policy-brief belum di-wire").into_response();
    };
    match ops.get_policy_brief_detail(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "policy brief tidak ditemukan").into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct GenerateReq {
    periode: String,
    wilayah: Option<String>,
    komoditas_utama: Option<String>,
    inflasi_mtm_pct: Option<f64>,
    jumlah_alert_kritis: Option<u64>,
}

async fn generate_brief(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<GenerateReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter policy-brief belum di-wire").into_response();
    };
    let Some(ops) = live.ops_11_16 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter policy-brief belum di-wire").into_response();
    };

    // Retrieve historical EWS/intervensi context from `ml-memory` (HNSW + `f16` `.safetensors`)
    // and generate narrative strictly OUTSIDE any DB transaction.
    let periode = match normalize_single_line("periode", &body.periode, 1, 40) {
        Ok(v) => v,
        Err(e) => return map_err(e),
    };
    let wilayah = match body.wilayah.as_deref() {
        Some(w) if !w.trim().is_empty() => match normalize_single_line("wilayah", w, 1, 100) {
            Ok(v) => v,
            Err(e) => return map_err(e),
        },
        _ => "Provinsi Aceh".into(),
    };
    let komoditas = match body.komoditas_utama.as_deref() {
        Some(k) if !k.trim().is_empty() => match normalize_single_line("komoditas_utama", k, 1, 100) {
            Ok(v) => v,
            Err(e) => return map_err(e),
        },
        _ => "Cabai Merah".into(),
    };
    if let Some(inf) = body.inflasi_mtm_pct
        && (!inf.is_finite() || !(-100.0..=500.0).contains(&inf))
    {
        return ApiError::new(ProblemCode::ValidationFailed, "inflasi_mtm_pct tidak valid").into_response();
    }
    let rag_hits = live
        .brief_memory
        .as_ref()
        .map(|m| m.retrieve_context(&wilayah, &komoditas, 3))
        .unwrap_or_default();

    let facts = BriefFacts {
        periode: periode.clone(),
        wilayah,
        komoditas_utama: komoditas,
        inflasi_mtm_pct: body.inflasi_mtm_pct.unwrap_or(0.0),
        jumlah_alert_kritis: body.jumlah_alert_kritis.unwrap_or(0),
    };
    let (mut draft, model_used) = match live.claude {
        Some(c) => c.generate_async(&facts).await,
        None => (generate_template_fallback(&facts, Utc::now()), "template_fallback".into()),
    };
    if !rag_hits.is_empty() {
        draft.isi_markdown.push_str("\n\n## Konteks Historis Memori (RAG)\n");
        for hit in &rag_hits {
            draft.isi_markdown.push_str(&format!(
                "- **[{}]** ({}, skor {:.3}): {}\n",
                hit.id, hit.source_type, hit.score, hit.text
            ));
        }
    }
    let konten = json!({
        "markdown": draft.isi_markdown,
        "facts": facts,
        "rag_context": rag_hits,
    });

    match ops
        .save_generated_brief_tx(
            &body.periode,
            &draft.judul,
            &draft.isi_markdown,
            &draft.sumber_generator,
            &model_used,
            konten,
            uid,
            Some(&p),
        )
        .await
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(json!({
                "code": "OK",
                "data": {
                    "id": id,
                    "judul": draft.judul,
                    "sumber_generator": draft.sumber_generator,
                    "status": "DRAF",
                    "rag_context": rag_hits,
                }
            })),
        )
            .into_response(),
        Err(e) => map_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkBriefReq {
    ids: Vec<Uuid>,
    status: String,
}

async fn bulk_brief(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<BulkBriefReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Err(e) = validate_code("status", &body.status, 2, 40) {
        return map_err(e);
    }
    if matches!(body.status.to_ascii_uppercase().as_str(), "DISETUJUI" | "DIDISTRIBUSIKAN")
        && !p.has_permission("brief.setujui")
    {
        return ApiError::new(ProblemCode::Forbidden, "memerlukan izin brief.setujui").into_response();
    }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_11_16) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter policy-brief belum di-wire").into_response();
    };
    match ops.bulk_brief_status_tx(&body.ids, &body.status, uid, Some(&p)).await {
        Ok(updated) => Json(json!({ "code": "OK", "data": { "updated": updated } })).into_response(),
        Err(e) => map_err(e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/policy-brief", get(list_briefs))
        .route("/v1/policy-brief/generate", post(generate_brief))
        .route("/v1/policy-brief/bulk", post(bulk_brief))
        .route("/v1/policy-brief/{id}", get(get_brief_detail))
}
