//! Audit Trail Admin routes: 4 `/admin/v1/audit*` `RouteSpec` declarations + `/v1/audit*`
//! BFF transition aliases, wired live to PostgreSQL & `garda-audit-v1` chain verification.

use std::sync::Arc;

use axum::extract::{Extension, Path, Query, RawQuery, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use backoffice::rbac::AUDIT_READ_PERMISSION;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, Utc};
use http::{HeaderMap, HeaderValue, header};
use http_core::{ApiError, ProblemCode};
use kernel::{Principal, reject_unsafe_chars};
use postgres_primary::{AuditListQuery, PgDomainRepo};
use serde::Deserialize;
use serde_json::json;

use crate::access::{AdminAccessConfig, check_client_key};
use crate::live::AdminLiveDeps;
use crate::registry::{RouteSpec, SpecMethod};

pub mod specs {
    use super::*;

    pub const AUDIT_LIST: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit",
        AUDIT_READ_PERMISSION,
        "Daftar audit log (filter & paginasi)",
    );
    pub const AUDIT_EXPORT: RouteSpec = RouteSpec {
        timeout_secs: 15,
        ..RouteSpec::perm(
            SpecMethod::Get,
            "/admin/v1/audit/export",
            AUDIT_READ_PERMISSION,
            "Ekspor audit log CSV (PII tersamar)",
        )
    };
    pub const AUDIT_INTEGRITY: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit/integritas",
        AUDIT_READ_PERMISSION,
        "Verifikasi terakhir rantai hash garda-audit-v1, partisi, dan arsip",
    );
    pub const AUDIT_GET: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/audit/{id}",
        AUDIT_READ_PERMISSION,
        "Detail entri audit log",
    );
}

pub fn route_specs() -> Vec<RouteSpec> {
    vec![
        specs::AUDIT_LIST,
        specs::AUDIT_EXPORT,
        specs::AUDIT_INTEGRITY,
        specs::AUDIT_GET,
    ]
}

#[derive(Debug, Default, Deserialize)]
struct AuditQuery {
    entitas: Option<String>,
    entitas_id: Option<String>,
    aksi: Option<String>,
    hasil: Option<String>,
    #[serde(alias = "aktor_email")]
    aktor: Option<String>,
    peran: Option<String>,
    correlation_id: Option<String>,
    dari: Option<String>,
    sampai: Option<String>,
    #[serde(alias = "search")]
    q: Option<String>,
    cursor: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

/// A day in Aceh time (`YYYY-MM-DD`) or an exact RFC 3339 moment. The last day of a range counts as a whole.
fn batas_waktu(raw: &str, akhir: bool) -> Option<DateTime<Utc>> {
    if let Ok(t) = DateTime::parse_from_rfc3339(raw) {
        return Some(t.with_timezone(&Utc));
    }
    let hari = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
    let hari = if akhir { hari.succ_opt()? } else { hari };
    let wib = FixedOffset::east_opt(7 * 3600)?;
    Some(hari.and_time(NaiveTime::MIN).and_local_timezone(wib).single()?.with_timezone(&Utc))
}

impl AuditQuery {
    /// Checked filters; the message says which parameter is wrong.
    fn saring(&self) -> Result<AuditListQuery<'_>, String> {
        for (nama, nilai) in [
            ("entitas", &self.entitas),
            ("entitas_id", &self.entitas_id),
            ("aksi", &self.aksi),
            ("hasil", &self.hasil),
            ("aktor", &self.aktor),
            ("peran", &self.peran),
            ("correlation_id", &self.correlation_id),
            ("q", &self.q),
            ("cursor", &self.cursor),
        ] {
            if let Some(s) = nilai
                && (s.len() > 200 || reject_unsafe_chars(nama, s, false).is_err())
            {
                return Err(format!("parameter filter {nama} mengandung karakter tidak valid atau terlalu panjang"));
            }
        }
        let hasil = self.hasil.as_deref().filter(|s| !s.is_empty());
        if hasil.is_some_and(|h| !matches!(h, "BERHASIL" | "GAGAL" | "DITOLAK")) {
            return Err("hasil harus BERHASIL, GAGAL, atau DITOLAK".into());
        }
        let waktu = |nama: &str, nilai: &Option<String>, akhir| match nilai.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(None),
            Some(raw) => batas_waktu(raw, akhir).map(Some).ok_or(format!("parameter {nama} harus berformat YYYY-MM-DD")),
        };
        Ok(AuditListQuery {
            entitas: self.entitas.as_deref(),
            entitas_id: self.entitas_id.as_deref(),
            aksi: self.aksi.as_deref(),
            hasil,
            aktor: self.aktor.as_deref(),
            q: self.q.as_deref(),
            correlation_id: self.correlation_id.as_deref(),
            peran: self.peran.as_deref(),
            dari: waktu("dari", &self.dari, false)?,
            sebelum: waktu("sampai", &self.sampai, true)?,
            ..AuditListQuery::default()
        })
    }
}

fn repo(deps: Option<Extension<AdminLiveDeps>>) -> Result<Arc<PgDomainRepo>, Box<Response>> {
    deps.and_then(|Extension(d)| d.domain).ok_or_else(|| {
        Box::new(
            ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk audit belum di-wire").into_response(),
        )
    })
}

fn tidak_valid(pesan: String) -> Response {
    ApiError::new(ProblemCode::ValidationFailed, pesan).into_response()
}

async fn list_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let filter = match q.saring() {
        Ok(f) => f,
        Err(pesan) => return tidak_valid(pesan),
    };
    let cursor = match q.cursor.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::parse::<i64>).transpose() {
        Ok(c) => c,
        Err(_) => return tidak_valid("cursor tidak valid".into()),
    };
    let repo = match repo(deps) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let page = q.page.unwrap_or(1).max(1);
    let offset = if cursor.is_some() { 0 } else { (page - 1) * limit };
    match repo.list_audit_query(AuditListQuery { cursor, limit, offset, ..filter }).await {
        Ok((items, total)) => {
            let lanjut = (offset + (items.len() as i64) < total).then(|| items.last().map(|r| r["id"].clone())).flatten();
            let mut halaman = json!({ "items": items });
            if let Some(id) = lanjut {
                halaman["next_cursor"] = id;
            }
            Json(json!({ "code": "OK", "data": halaman, "meta": { "total": total, "page": page, "limit": limit } })).into_response()
        }
        Err(e) => http_core::internal_error("audit", e),
    }
}

async fn get_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if id.len() > 64 || reject_unsafe_chars("id", &id, false).is_err() {
        return tidak_valid("id audit tidak valid".into());
    }
    let repo = match repo(deps) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    match repo.get_audit(&id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "Entri audit tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("audit", e),
    }
}

async fn check_integrity(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let repo = match repo(deps) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    match repo.audit_integritas().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("audit", e),
    }
}

async fn export_audit(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    RawQuery(kueri): RawQuery,
    Query(q): Query<AuditQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let filter = match q.saring() {
        Ok(f) => f,
        Err(pesan) => return tidak_valid(pesan),
    };
    let repo = match repo(deps) {
        Ok(r) => r,
        Err(r) => return *r,
    };
    let principal = principal.map(|Extension(p)| p);
    match repo.ekspor_audit(filter, kueri.as_deref().unwrap_or_default(), principal.as_ref()).await {
        Ok((csv, baris, terpotong)) => {
            let mut resp = csv.into_response();
            let h = resp.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/csv; charset=utf-8"));
            h.insert(header::CONTENT_DISPOSITION, HeaderValue::from_static("attachment; filename=\"audit-trail.csv\""));
            h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
            h.insert("x-export-rows", HeaderValue::from(baris));
            if terpotong {
                h.insert("x-export-truncated", HeaderValue::from_static("true"));
            }
            resp
        }
        Err(e) => http_core::internal_error("audit", e),
    }
}

pub fn routes(cfg: AdminAccessConfig) -> Router {
    Router::new()
        .route("/admin/v1/audit", get(list_audit))
        .route("/v1/audit", get(list_audit))
        .route("/admin/v1/audit/export", get(export_audit))
        .route("/v1/audit/export", get(export_audit))
        .route("/admin/v1/audit/integritas", get(check_integrity))
        .route("/v1/audit/integritas", get(check_integrity))
        .route("/admin/v1/audit/{id}", get(get_audit))
        .route("/v1/audit/{id}", get(get_audit))
        .with_state(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_of_days_covers_the_last_day_in_aceh_time() {
        let q = AuditQuery { dari: Some("2026-12-01".into()), sampai: Some("2026-12-02".into()), ..AuditQuery::default() };
        let f = q.saring().unwrap();
        assert_eq!(f.dari.unwrap().to_rfc3339(), "2026-11-30T17:00:00+00:00");
        assert_eq!(f.sebelum.unwrap().to_rfc3339(), "2026-12-02T17:00:00+00:00");
        assert!(AuditQuery { dari: Some("01/12/2026".into()), ..AuditQuery::default() }.saring().is_err());
        assert!(AuditQuery { hasil: Some("SUKSES".into()), ..AuditQuery::default() }.saring().is_err());
    }
}
