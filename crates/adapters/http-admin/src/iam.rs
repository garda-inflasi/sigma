//! IAM Admin routes: all 22 `/users`, `/roles`, `/permissions` `RouteSpec` declarations
//! guarded by `pengguna.kelola` (fail-closed) — ALL LIVE with transactional `audit_log`
//! (dual-actor impersonation metadata) and Redis permission cache invalidation (TTL <= 15s).

use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use backoffice::MANAGE_USERS_PERMISSION;
use chrono::{DateTime, Utc};
use http::{HeaderMap, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode};
use kernel::{
    KernelError, MAX_BULK_ITEMS, Principal, normalize_single_line, reject_unsafe_chars,
    validate_code, validate_email, validate_enum, validate_name, validate_org,
    validate_phone_e164, validate_wilayah_kode,
};
use postgres_primary::sesi_ops::Asal;
use rand::RngCore;
use security::password::hash_password;
use security::sha256_hex;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::access::{AdminAccessConfig, check_client_key};
use crate::live::AdminLiveDeps;
use crate::registry::{RouteSpec, SpecMethod};

const MAX_IMPORT_BYTES: usize = 1024 * 1024;

fn new_opaque_token() -> String {
    let mut buf = [0u8; 32];
    rand::rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn map_iam_err(e: KernelError) -> Response {
    let (code, detail) = match e {
        KernelError::Validation(m) => (ProblemCode::ValidationFailed, m),
        KernelError::NotFound(m) => (ProblemCode::NotFound, m),
        KernelError::Conflict(m) => (ProblemCode::Conflict, m),
        KernelError::Forbidden(m) => (ProblemCode::Forbidden, m),
        KernelError::Unauthorized(m) => (ProblemCode::Unauthorized, m),
        other => {
            tracing::error!(error = %other, "internal error in admin IAM handler");
            (ProblemCode::InternalError, "Terjadi kesalahan internal server.".into())
        }
    };
    ApiError::new(code, detail).into_response()
}

pub mod specs {
    use super::*;

    pub const USERS_CREATE: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users",
        MANAGE_USERS_PERMISSION,
        "Buat pengguna baru",
    );
    pub const USERS_LIST: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/users",
        MANAGE_USERS_PERMISSION,
        "Daftar pengguna (filter/sort/paginasi)",
    );
    pub const USERS_BULK: RouteSpec = RouteSpec {
        body_limit_bytes: 256 * 1024,
        timeout_secs: 15,
        ..RouteSpec::perm(
            SpecMethod::Post,
            "/admin/v1/users/bulk",
            MANAGE_USERS_PERMISSION,
            "Aksi massal pengguna",
        )
    };
    pub const USERS_INVITE: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/undang",
        MANAGE_USERS_PERMISSION,
        "Kirim undangan aktivasi pengguna",
    );
    pub const USERS_IMPORT: RouteSpec = RouteSpec {
        body_limit_bytes: 1024 * 1024,
        timeout_secs: 15,
        ..RouteSpec::perm(
            SpecMethod::Post,
            "/admin/v1/users/impor",
            MANAGE_USERS_PERMISSION,
            "Impor CSV pengguna (maks 1 MB)",
        )
    };
    pub const USERS_EXPORT: RouteSpec = RouteSpec {
        timeout_secs: 15,
        ..RouteSpec::perm(
            SpecMethod::Get,
            "/admin/v1/users/ekspor",
            MANAGE_USERS_PERMISSION,
            "Ekspor CSV pengguna (PII masker)",
        )
    };
    pub const USERS_RESEND_INVITE: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/undang-ulang",
        MANAGE_USERS_PERMISSION,
        "Kirim ulang undangan pengguna",
    );
    pub const USERS_GET: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/users/{id}",
        MANAGE_USERS_PERMISSION,
        "Detail pengguna",
    );
    pub const USERS_UPDATE: RouteSpec = RouteSpec::perm(
        SpecMethod::Patch,
        "/admin/v1/users/{id}",
        MANAGE_USERS_PERMISSION,
        "Perbarui profil/status pengguna",
    );
    pub const USERS_DELETE: RouteSpec = RouteSpec::perm(
        SpecMethod::Delete,
        "/admin/v1/users/{id}",
        MANAGE_USERS_PERMISSION,
        "Hapus pengguna",
    );
    pub const USERS_RESET_PASSWORD: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/reset-password",
        MANAGE_USERS_PERMISSION,
        "Paksa reset kata sandi pengguna",
    );
    pub const USERS_UNLOCK: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/buka-kunci",
        MANAGE_USERS_PERMISSION,
        "Buka lockout akun pengguna",
    );
    pub const USERS_REVOKE_SESSIONS: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/revoke-sessions",
        MANAGE_USERS_PERMISSION,
        "Cabut seluruh sesi pengguna",
    );
    pub const USERS_SET_ROLES: RouteSpec = RouteSpec::perm(
        SpecMethod::Put,
        "/admin/v1/users/{id}/roles",
        MANAGE_USERS_PERMISSION,
        "Ubah peran pengguna",
    );
    pub const USERS_RESET_MFA: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/reset-mfa",
        MANAGE_USERS_PERMISSION,
        "Reset MFA pengguna oleh admin",
    );
    pub const USERS_ROLE_HISTORY: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/users/{id}/riwayat-peran",
        MANAGE_USERS_PERMISSION,
        "Riwayat perubahan peran pengguna",
    );
    pub const USERS_LIST_PERMS: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/users/{id}/permissions",
        MANAGE_USERS_PERMISSION,
        "Daftar izin langsung pengguna",
    );
    pub const USERS_GRANT_PERM: RouteSpec = RouteSpec::perm(
        SpecMethod::Post,
        "/admin/v1/users/{id}/permissions",
        MANAGE_USERS_PERMISSION,
        "Berikan izin langsung pengguna",
    );
    pub const USERS_REVOKE_PERM: RouteSpec = RouteSpec::perm(
        SpecMethod::Delete,
        "/admin/v1/users/{id}/permissions/{izin}",
        MANAGE_USERS_PERMISSION,
        "Cabut izin langsung pengguna",
    );
    pub const ROLES_LIST: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/roles",
        MANAGE_USERS_PERMISSION,
        "Daftar peran & matriks izin",
    );
    pub const ROLES_SET_PERMS: RouteSpec = RouteSpec::perm(
        SpecMethod::Put,
        "/admin/v1/roles/{id}/permissions",
        MANAGE_USERS_PERMISSION,
        "Ubah matriks izin peran",
    );
    pub const PERMISSIONS_LIST: RouteSpec = RouteSpec::perm(
        SpecMethod::Get,
        "/admin/v1/permissions",
        MANAGE_USERS_PERMISSION,
        "Katalog izin RBAC",
    );
}

pub fn route_specs() -> Vec<RouteSpec> {
    vec![
        specs::USERS_CREATE,
        specs::USERS_LIST,
        specs::USERS_BULK,
        specs::USERS_INVITE,
        specs::USERS_IMPORT,
        specs::USERS_EXPORT,
        specs::USERS_RESEND_INVITE,
        specs::USERS_GET,
        specs::USERS_UPDATE,
        specs::USERS_DELETE,
        specs::USERS_RESET_PASSWORD,
        specs::USERS_UNLOCK,
        specs::USERS_REVOKE_SESSIONS,
        specs::USERS_SET_ROLES,
        specs::USERS_RESET_MFA,
        specs::USERS_ROLE_HISTORY,
        specs::USERS_LIST_PERMS,
        specs::USERS_GRANT_PERM,
        specs::USERS_REVOKE_PERM,
        specs::ROLES_LIST,
        specs::ROLES_SET_PERMS,
        specs::PERMISSIONS_LIST,
    ]
}

#[derive(Debug, Default, Deserialize)]
struct PageQuery {
    #[serde(alias = "search")]
    q: Option<String>,
    peran: Option<String>,
    status: Option<String>,
    lapis: Option<String>,
    mfa: Option<String>,
    terkunci: Option<String>,
    sort: Option<String>,
    arah: Option<String>,
    ids: Option<String>,
    page: Option<i64>,
    limit: Option<i64>,
}

fn saringan_tidak_valid(q: &PageQuery) -> Option<Response> {
    for (field, val) in [
        ("q", q.q.as_deref()),
        ("peran", q.peran.as_deref()),
        ("status", q.status.as_deref()),
        ("lapis", q.lapis.as_deref()),
        ("mfa", q.mfa.as_deref()),
        ("terkunci", q.terkunci.as_deref()),
        ("sort", q.sort.as_deref()),
        ("arah", q.arah.as_deref()),
    ] {
        if let Some(s) = val
            && (s.len() > 200 || reject_unsafe_chars(field, s, false).is_err())
        {
            return Some(ApiError::new(
                ProblemCode::ValidationFailed,
                format!("parameter filter {field} tidak valid"),
            )
            .into_response());
        }
    }
    None
}

async fn list_users(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk IAM belum di-wire").into_response();
    };
    if let Some(galat) = saringan_tidak_valid(&q) {
        return galat;
    }
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let page = q.page.unwrap_or(1).max(1);
    match repo
        .list_users_query(postgres_primary::UserListQuery {
            search: q.q.as_deref(),
            peran: q.peran.as_deref(),
            status: q.status.as_deref(),
            lapis: q.lapis.as_deref(),
            mfa: q.mfa.as_deref(),
            terkunci: q.terkunci.as_deref(),
            sort: q.sort.as_deref(),
            arah: q.arah.as_deref(),
            ids: None,
            limit,
            offset: (page - 1) * limit,
        })
        .await
    {
        Ok((items, total)) => Json(json!({
            "code": "200",
            "data": {
                "items": items,
                "total": total,
                "page": page,
                "limit": limit,
            }
        }))
        .into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn list_roles(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk IAM belum di-wire").into_response();
    };
    match repo.list_roles().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn list_permissions(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk IAM belum di-wire").into_response();
    };
    match repo.list_permissions().await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => map_iam_err(e),
    }
}

/// `GET /users/ekspor`: CSV dengan saringan daftar yang sama dan, opsional, hanya id terpilih.
async fn export_users(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Query(q): Query<PageQuery>,
) -> Response {
    const MAKS_ID: usize = 500;
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some((ops, repo)) = deps.and_then(|Extension(d)| d.ops.zip(d.domain)) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    if let Some(galat) = saringan_tidak_valid(&q) {
        return galat;
    }
    // Nilai asing atau pilihan yang ternyata kosong tidak boleh diam-diam menjadi "semua pengguna".
    for (nama, nilai) in [("mfa", &q.mfa), ("terkunci", &q.terkunci)] {
        if nilai.as_deref().is_some_and(|v| !matches!(v.trim(), "" | "true" | "false")) {
            return ApiError::new(ProblemCode::ValidationFailed, format!("parameter {nama} harus true atau false")).into_response();
        }
    }
    let ids = match q.ids.as_deref().map(|s| s.split(',').map(|id| Uuid::parse_str(id.trim())).collect::<Result<Vec<_>, _>>()) {
        None => None,
        Some(Ok(ids)) if ids.len() <= MAKS_ID => Some(ids),
        Some(Ok(_)) => {
            return ApiError::new(ProblemCode::ValidationFailed, format!("Pilih paling banyak {MAKS_ID} pengguna, atau ekspor semua hasil filter.")).into_response();
        }
        Some(Err(_)) => return ApiError::new(ProblemCode::ValidationFailed, "Daftar id pengguna tidak valid.").into_response(),
    };
    let (items, total) = match repo
        .list_users_query(postgres_primary::UserListQuery {
            search: q.q.as_deref(),
            peran: q.peran.as_deref(),
            status: q.status.as_deref(),
            lapis: q.lapis.as_deref(),
            mfa: q.mfa.as_deref(),
            terkunci: q.terkunci.as_deref(),
            sort: None,
            arah: None,
            ids: ids.as_deref(),
            limit: postgres_primary::EKSPOR_PENGGUNA_MAKS_BARIS,
            offset: 0,
        })
        .await
    {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let terpotong = total > postgres_primary::EKSPOR_PENGGUNA_MAKS_BARIS;
    let saringan = json!({
        "baris": items.len(), "terpotong": terpotong, "search": q.q, "peran": q.peran, "status": q.status,
        "lapis": q.lapis, "mfa": q.mfa, "terkunci": q.terkunci, "jumlah_id": ids.as_ref().map_or(0, Vec::len),
    });
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.export_users_csv(&items, saringan, p_ref).await {
        Ok(csv) => {
            let tanggal = (Utc::now() + chrono::TimeDelta::hours(7)).format("%Y-%m-%d");
            let mut resp = (
                [
                    ("content-type", "text/csv; charset=utf-8".to_string()),
                    ("content-disposition", format!("attachment; filename=\"pengguna-{tanggal}.csv\"")),
                    ("cache-control", "no-store".to_string()),
                    ("x-export-rows", items.len().to_string()),
                ],
                csv,
            )
                .into_response();
            if terpotong {
                resp.headers_mut().insert("x-export-truncated", http::HeaderValue::from_static("true"));
            }
            resp
        }
        Err(e) => map_iam_err(e),
    }
}

async fn get_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Ok(id) = Uuid::parse_str(&id) else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    match ops.get_user_by_id(id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn unlock_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    let (actor_id, actor_role) = p_ref
        .map(|p| (Uuid::parse_str(&p.user_id).ok(), p.role.clone()))
        .unwrap_or((None, "ADMIN_SISTEM".into()));
    match ops.unlock_account_with_principal(id, actor_id, &actor_role, p_ref).await {
        Ok(was_locked) => Json(json!({
            "code": "OK",
            "message": "Kunci login dibuka",
            "data": { "id": id, "terkunci_sebelumnya": was_locked }
        }))
        .into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn revoke_user_sessions(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(auth_ops) = live.auth_ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(actor) = principal.and_then(|Extension(p)| Uuid::parse_str(&p.user_id).ok()) else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    match auth_ops.revoke_sessions_audited(id, None, (actor, "FORCE_LOGOUT"), &Asal::default()).await {
        Ok(fids) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            Json(json!({
                "code": "OK",
                "data": { "id": id, "dicabut": fids.len() },
                "revoked_sessions": fids.len()
            }))
            .into_response()
        }
        Err(e) => map_iam_err(e),
    }
}

async fn list_user_perms(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let langsung = match ops.list_user_direct_permissions(id).await {
        Ok(d) => d,
        Err(e) => return map_iam_err(e),
    };
    let mut peran = String::new();
    let mut dari_peran: Vec<String> = Vec::new();
    let mut efektif: Vec<String> = Vec::new();
    if let Some(domain) = live.domain
        && let Ok(Some(me)) = domain.get_me(&id.to_string()).await
        && let Some(role) = me["role"].as_str()
    {
        peran = role.to_string();
        if let Ok(eff) = domain.effective_permissions(id, role).await {
            efektif = eff;
        }
        let aktif_langsung: std::collections::HashSet<String> = langsung
            .iter()
            .filter(|v| v["aktif"].as_bool() == Some(true))
            .filter_map(|v| v["izin"].as_str().map(ToOwned::to_owned))
            .collect();
        dari_peran = efektif
            .iter()
            .filter(|p| !aktif_langsung.contains(*p))
            .cloned()
            .collect();
    }
    Json(json!({
        "code": "200",
        "data": {
            "peran": peran,
            "izin_peran": dari_peran,
            "dari_peran": dari_peran,
            "langsung": langsung,
            "efektif": efektif,
        }
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct GrantPermReq {
    #[serde(alias = "izin")]
    permission: String,
    alasan: Option<String>,
    berlaku_sampai: Option<DateTime<Utc>>,
}

async fn grant_user_perm(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<GrantPermReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let perm = match validate_code("izin", &body.permission, 2, 64) {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let alasan = match body.alasan.as_deref() {
        Some(a) if !a.trim().is_empty() => match normalize_single_line("alasan", a, 1, 250) {
            Ok(v) => v,
            Err(e) => return map_iam_err(e),
        },
        _ => "admin".to_string(),
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    let actor_id = p_ref.and_then(|p| Uuid::parse_str(&p.user_id).ok());
    match ops
        .grant_user_permission_with_principal(
            id,
            &perm,
            &alasan,
            actor_id,
            body.berlaku_sampai,
            p_ref,
        )
        .await
    {
        Ok(()) => {
            if let Some(ref r) = live.redis {
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            (
                StatusCode::CREATED,
                Json(json!({
                    "code": "201",
                    "message": "Izin langsung diberikan",
                    "data": {
                        "izin": body.permission,
                        "aktif": true,
                        "berlaku_sampai": body.berlaku_sampai,
                    }
                })),
            )
                .into_response()
        }
        Err(e) => map_iam_err(e),
    }
}

async fn revoke_user_perm(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path((id, izin)): Path<(Uuid, String)>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    let actor_id = p_ref.and_then(|p| Uuid::parse_str(&p.user_id).ok());
    match ops.revoke_user_permission_with_principal(id, &izin, actor_id, p_ref).await {
        Ok(true) => {
            if let Some(ref r) = live.redis {
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            Json(json!({
                "code": "OK",
                "message": "Izin langsung dicabut",
                "data": { "id": id, "izin": izin }
            }))
            .into_response()
        }
        Ok(false) => ApiError::new(ProblemCode::NotFound, "izin langsung tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct CreateUserReq {
    id: Option<Uuid>,
    nama: String,
    email: String,
    #[serde(alias = "peran")]
    role: String,
    lembaga: String,
    kabupaten_kode: Option<String>,
    telepon: Option<String>,
    password: Option<String>,
    status: Option<String>,
}

async fn create_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<CreateUserReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let nama = match validate_name("nama", &body.nama, 120) {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let email = match validate_email(&body.email) {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let role = match validate_code("peran", &body.role, 2, 48) {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let lembaga = match validate_org("lembaga", &body.lembaga) {
        Ok(v) => v,
        Err(e) => return map_iam_err(e),
    };
    let kab = match body.kabupaten_kode.as_deref() {
        Some(k) if !k.trim().is_empty() => match validate_wilayah_kode(k) {
            Ok(v) => Some(v),
            Err(e) => return map_iam_err(e),
        },
        _ => None,
    };
    let tel = match body.telepon.as_deref() {
        Some(t) if !t.trim().is_empty() => match validate_phone_e164(t) {
            Ok(v) => Some(v),
            Err(e) => return map_iam_err(e),
        },
        _ => None,
    };
    let pw_hash = match body.password {
        Some(ref pw) if !pw.is_empty() => match hash_password(pw) {
            Ok(h) => Some(h),
            Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
        },
        _ => None,
    };
    let status = match body.status.as_deref() {
        Some(s) => match validate_enum("status", s, &["AKTIF", "NONAKTIF", "MENUNGGU", "TERKUNCI"]) {
            Ok(v) => v,
            Err(e) => return map_iam_err(e),
        },
        None => if pw_hash.is_some() { "AKTIF" } else { "MENUNGGU" },
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops
        .create_user_tx(
            body.id,
            &nama,
            &email,
            &role,
            &lembaga,
            kab.as_deref(),
            tel.as_deref(),
            pw_hash.as_deref(),
            status,
            p_ref,
        )
        .await
    {
        Ok(id) => (
            StatusCode::CREATED,
            Json(json!({ "code": "201", "data": { "id": id } })),
        )
            .into_response(),
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct UpdateUserReq {
    nama: Option<String>,
    email: Option<String>,
    #[serde(alias = "role")]
    peran: Option<String>,
    lapis: Option<String>,
    lembaga: Option<String>,
    kabupaten_kode: Option<String>,
    status: Option<String>,
    telepon: Option<String>,
}

async fn update_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<UpdateUserReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let nama = match body.nama.as_deref() {
        Some(v) => match validate_name("nama", v, 120) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        None => None,
    };
    let email = match body.email.as_deref() {
        Some(v) => match validate_email(v) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        None => None,
    };
    let peran = match body.peran.as_deref() {
        Some(v) => match validate_code("peran", v, 2, 48) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        None => None,
    };
    let lapis = match body.lapis.as_deref() {
        Some(v) => match validate_code("lapis", v, 2, 48) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        None => None,
    };
    let lembaga = match body.lembaga.as_deref() {
        Some(v) => match validate_org("lembaga", v) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        None => None,
    };
    let kab = match body.kabupaten_kode.as_deref() {
        Some(v) if !v.trim().is_empty() => match validate_wilayah_kode(v) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        _ => None,
    };
    let status = match body.status.as_deref() {
        Some(v) => match validate_enum("status", v, &["AKTIF", "NONAKTIF", "MENUNGGU", "TERKUNCI"]) {
            Ok(s) => Some(s),
            Err(e) => return map_iam_err(e),
        },
        None => None,
    };
    let tel = match body.telepon.as_deref() {
        Some(v) if !v.trim().is_empty() => match validate_phone_e164(v) { Ok(s) => Some(s), Err(e) => return map_iam_err(e) },
        _ => None,
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops
        .update_user_full_tx(
            id,
            nama.as_deref(),
            email.as_deref(),
            peran.as_deref(),
            lapis.as_deref(),
            lembaga.as_deref(),
            kab.as_deref(),
            status,
            tel.as_deref(),
            p_ref,
        )
        .await
    {
        Ok((true, fids)) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            match ops.get_user_by_id(id).await {
                Ok(Some(user)) => Json(json!({ "code": "OK", "message": "Pengguna diperbarui", "data": user })).into_response(),
                Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
                Err(e) => map_iam_err(e),
            }
        }
        Ok((false, _)) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn delete_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.delete_user_tx(id, p_ref).await {
        Ok((true, fids)) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            Json(json!({
                "code": "OK",
                "message": "Pengguna dihapus",
                "data": { "id": id },
                "revoked_sessions": fids.len()
            }))
            .into_response()
        }
        Ok((false, _)) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct BulkUsersReq {
    ids: Vec<Uuid>,
    action: String,
}

async fn bulk_users(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<BulkUsersReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    if body.ids.is_empty() || body.ids.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah ids bulk harus 1 hingga {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    if let Err(e) = validate_code("action", &body.action, 2, 40) {
        return map_iam_err(e);
    }
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.bulk_users_tx(&body.ids, &body.action, p_ref).await {
        Ok((affected, fids)) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
                for uid in &body.ids {
                    r.invalidate_user_permissions(&uid.to_string()).await;
                }
            }
            let is_session_action = matches!(body.action.as_str(), "akhiri_sesi" | "revoke_sessions");
            let berhasil = if is_session_action {
                body.ids.len() as u64
            } else {
                affected
            };
            let gagal = (body.ids.len() as u64).saturating_sub(berhasil);
            Json(json!({
                "code": "OK",
                "data": {
                    "berhasil": berhasil,
                    "gagal": gagal,
                    "dicabut": fids.len()
                },
                "affected": affected,
                "revoked_sessions": fids.len()
            }))
            .into_response()
        }
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct InviteUserReq {
    nama: String,
    email: String,
    #[serde(alias = "peran")]
    role: String,
    lembaga: String,
    kabupaten_kode: Option<String>,
}

async fn invite_user(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<InviteUserReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let nama = match validate_name("nama", &body.nama, 120) { Ok(v) => v, Err(e) => return map_iam_err(e) };
    let email = match validate_email(&body.email) { Ok(v) => v, Err(e) => return map_iam_err(e) };
    let role = match validate_code("peran", &body.role, 2, 48) { Ok(v) => v, Err(e) => return map_iam_err(e) };
    let lembaga = match validate_org("lembaga", &body.lembaga) { Ok(v) => v, Err(e) => return map_iam_err(e) };
    let kab = match body.kabupaten_kode.as_deref() {
        Some(k) if !k.trim().is_empty() => match validate_wilayah_kode(k) { Ok(v) => Some(v), Err(e) => return map_iam_err(e) },
        _ => None,
    };
    let raw_token = new_opaque_token();
    let token_hash = sha256_hex(raw_token.as_bytes());
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops
        .invite_user_tx(
            &nama,
            &email,
            &role,
            &lembaga,
            kab.as_deref(),
            &token_hash,
            p_ref,
        )
        .await
    {
        Ok((uid, email_addr)) => {
            let email_terkirim = match live.email {
                Some(ref email_adapter) => match email_adapter.send_invitation(&email_addr, &body.nama, &raw_token).await {
                    Ok(()) => true,
                    Err(err) => {
                        tracing::error!(error = %err, user_id = %uid, "gagal mengirim email undangan");
                        false
                    }
                },
                None => false,
            };
            let user_obj = match ops.get_user_by_id(uid).await {
                Ok(Some(u)) => u,
                _ => json!({ "id": uid, "email": email_addr, "status": "MENUNGGU", "nama": body.nama, "peran": body.role }),
            };
            let berlaku_sampai = Utc::now() + chrono::TimeDelta::hours(72);
            (
                StatusCode::CREATED,
                Json(json!({
                    "code": "OK",
                    "data": {
                        "id": uid,
                        "email": email_addr,
                        "status": "MENUNGGU",
                        "user": user_obj,
                        "berlaku_sampai": berlaku_sampai,
                        "email_terkirim": email_terkirim
                    }
                })),
            )
                .into_response()
        }
        Err(e) => map_iam_err(e),
    }
}

async fn resend_invite(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let raw_token = new_opaque_token();
    let token_hash = sha256_hex(raw_token.as_bytes());
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.resend_invitation_tx(id, &token_hash, p_ref).await {
        Ok(Some((nama, email_addr))) => {
            let email_terkirim = match live.email {
                Some(ref email_adapter) => match email_adapter.send_invitation(&email_addr, &nama, &raw_token).await {
                    Ok(()) => true,
                    Err(err) => {
                        tracing::error!(error = %err, user_id = %id, "gagal mengirim ulang email undangan");
                        false
                    }
                },
                None => false,
            };
            let user_obj = match ops.get_user_by_id(id).await {
                Ok(Some(u)) => u,
                _ => json!({ "id": id, "email": email_addr, "status": "MENUNGGU", "nama": nama }),
            };
            let berlaku_sampai = Utc::now() + chrono::TimeDelta::hours(72);
            Json(json!({
                "code": "OK",
                "message": "Undangan dikirim ulang",
                "data": {
                    "user": user_obj,
                    "berlaku_sampai": berlaku_sampai,
                    "email_terkirim": email_terkirim
                }
            }))
            .into_response()
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn import_users_csv(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    if body.len() > MAX_IMPORT_BYTES {
        return ApiError::new(ProblemCode::PayloadTooLarge, "ukuran CSV melebihi batas 1 MB").into_response();
    }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let email_aktif = live.email.is_some();
    // Accept both Next.js BFF JSON wrapper (`{ csv, dry_run }`) and raw UTF-8 CSV bytes.
    let (csv_owned, dry_run): (String, bool) = if body.first().is_some_and(|&b| b == b'{') {
        #[derive(Deserialize)]
        struct JsonCsvReq {
            csv: String,
            #[serde(default)]
            dry_run: bool,
        }
        match serde_json::from_slice::<JsonCsvReq>(&body) {
            Ok(req) => (req.csv, req.dry_run),
            Err(e) => {
                return ApiError::new(ProblemCode::ValidationFailed, format!("payload impor CSV tidak valid: {e}")).into_response();
            }
        }
    } else {
        match std::str::from_utf8(&body) {
            Ok(s) => (s.to_string(), false),
            Err(_) => {
                return ApiError::new(ProblemCode::ValidationFailed, "berkas CSV harus UTF-8 valid").into_response();
            }
        }
    };
    if csv_owned.len() > MAX_IMPORT_BYTES {
        return ApiError::new(ProblemCode::PayloadTooLarge, "ukuran CSV melebihi batas 1 MB").into_response();
    }
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.import_users_csv_with_options_tx(&csv_owned, dry_run, email_aktif, new_opaque_token, p_ref).await {
        Ok((report, undangan)) => {
            // Ratusan email lewat SMTP bisa makan waktu bermenit-menit; kirim di latar supaya jawaban tidak menunggu.
            if let Some(email) = live.email.filter(|_| !undangan.is_empty()) {
                tokio::spawn(async move {
                    for u in undangan {
                        if let Err(err) = email.send_invitation(&u.email, &u.nama, &u.token).await {
                            tracing::error!(error = %err, user_id = %u.user_id, "gagal mengirim email undangan impor");
                        }
                    }
                });
            }
            Json(json!({ "code": "OK", "data": report })).into_response()
        }
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Default, Deserialize)]
struct ResetPasswordAdminReq {
    new_password: Option<String>,
}

async fn reset_password_admin(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let parsed: ResetPasswordAdminReq = if body.is_empty() {
        ResetPasswordAdminReq::default()
    } else {
        serde_json::from_slice(&body).unwrap_or_default()
    };
    let temp_pw = parsed
        .new_password
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Garda!{}", &new_opaque_token()[..12]));
    let pw_hash = match hash_password(&temp_pw) {
        Ok(h) => h,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.reset_password_admin_tx(id, &pw_hash, p_ref).await {
        Ok(Some(fids)) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
            }
            Json(json!({
                "code": "OK",
                "message": "Kata sandi direset; pengguna wajib mengganti saat login berikutnya",
                "data": { "id": id },
                "revoked_sessions": fids.len()
            }))
            .into_response()
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn reset_mfa_admin(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.reset_mfa_admin_tx(id, p_ref).await {
        Ok(Some((was_active, fids))) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
            }
            Json(json!({
                "code": "OK",
                "data": { "id": id, "mfa_aktif_sebelumnya": was_active, "sesi_dicabut": fids.len() }
            }))
            .into_response()
        }
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct AssignRoleReq {
    #[serde(alias = "peran")]
    role: String,
}

async fn assign_role(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    LimitedJson(body): LimitedJson<AssignRoleReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let role = match validate_code("peran", &body.role, 2, 48) { Ok(v) => v, Err(e) => return map_iam_err(e) };
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops.assign_role_tx(id, &role, p_ref).await {
        Ok((true, fids)) => {
            if let Some(ref r) = live.redis {
                for fid in &fids {
                    r.mark_session_revoked(&fid.to_string(), 900).await;
                }
                r.invalidate_user_permissions(&id.to_string()).await;
            }
            match ops.get_user_by_id(id).await {
                Ok(Some(user)) => Json(json!({ "code": "OK", "message": "Peran pengguna diperbarui", "data": user })).into_response(),
                Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
                Err(e) => map_iam_err(e),
            }
        }
        Ok((false, _)) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn role_history(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<PageQuery>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(ops) = deps.and_then(|Extension(d)| d.ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    match ops.list_role_history(id, q.limit.unwrap_or(50)).await {
        Ok((items, terpotong)) => Json(json!({
            "code": "OK",
            "data": { "items": items, "terpotong": terpotong }
        }))
        .into_response(),
        Err(e) => map_iam_err(e),
    }
}

#[derive(Debug, Deserialize)]
struct SetRolePermsReq {
    permissions: Vec<String>,
    versi: Option<i64>,
}

async fn set_role_perms(
    State(cfg): State<AdminAccessConfig>,
    deps: Option<Extension<AdminLiveDeps>>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(role_id): Path<String>,
    LimitedJson(body): LimitedJson<SetRolePermsReq>,
) -> Response {
    if let Err(e) = check_client_key(&cfg, &headers) { return e.into_response(); }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    let Some(ops) = live.ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter IAM belum di-wire").into_response();
    };
    if let Err(e) = validate_code("role_id", &role_id, 2, 48) {
        return map_iam_err(e);
    }
    if body.permissions.len() > MAX_BULK_ITEMS {
        return ApiError::new(
            ProblemCode::ValidationFailed,
            format!("jumlah permissions maksimal {MAX_BULK_ITEMS}"),
        )
        .into_response();
    }
    for perm in &body.permissions {
        if let Err(e) = validate_code("permission", perm, 2, 64) {
            return map_iam_err(e);
        }
    }
    let p_ref = principal.as_ref().map(|Extension(p)| p);
    match ops
        .set_role_permissions_versioned_tx(&role_id, &body.permissions, body.versi, p_ref)
        .await
    {
        Ok(new_versi) => {
            if let Some(ref r) = live.redis {
                r.invalidate_all_permissions().await;
            }
            Json(json!({
                "code": "OK",
                "message": "Matriks izin peran diperbarui",
                "data": { "id": role_id, "versi": new_versi, "permissions": body.permissions }
            }))
            .into_response()
        }
        Err(KernelError::Conflict(msg)) if msg.contains("diubah admin lain") => (
            StatusCode::CONFLICT,
            Json(json!({
                "code": "ROLE_VERSION_CONFLICT",
                "kode": "ROLE_VERSION_CONFLICT",
                "message": msg,
                "detail": msg
            })),
        )
            .into_response(),
        Err(e) => map_iam_err(e),
    }
}

async fn client_key_middleware(
    State(cfg): State<AdminAccessConfig>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if let Err(e) = check_client_key(&cfg, req.headers()) {
        return e.into_response();
    }
    next.run(req).await
}

pub fn routes(cfg: AdminAccessConfig) -> Router {
    Router::new()
        .route("/admin/v1/users", get(list_users).post(create_user))
        .route("/v1/users", get(list_users).post(create_user))
        .route("/admin/v1/users/bulk", post(bulk_users))
        .route("/v1/users/bulk", post(bulk_users))
        .route("/admin/v1/users/undang", post(invite_user))
        .route("/v1/users/undang", post(invite_user))
        .route("/admin/v1/users/impor", post(import_users_csv))
        .route("/v1/users/impor", post(import_users_csv))
        .route("/admin/v1/users/ekspor", get(export_users))
        .route("/v1/users/ekspor", get(export_users))
        .route("/admin/v1/users/{id}/undang-ulang", post(resend_invite))
        .route("/v1/users/{id}/undang-ulang", post(resend_invite))
        .route(
            "/admin/v1/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        .route(
            "/v1/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        .route("/admin/v1/users/{id}/reset-password", post(reset_password_admin))
        .route("/v1/users/{id}/reset-password", post(reset_password_admin))
        .route("/admin/v1/users/{id}/buka-kunci", post(unlock_user))
        .route("/v1/users/{id}/buka-kunci", post(unlock_user))
        .route("/admin/v1/users/{id}/revoke-sessions", post(revoke_user_sessions))
        .route("/v1/users/{id}/revoke-sessions", post(revoke_user_sessions))
        .route("/admin/v1/users/{id}/roles", put(assign_role))
        .route("/v1/users/{id}/roles", put(assign_role))
        .route("/admin/v1/users/{id}/reset-mfa", post(reset_mfa_admin))
        .route("/v1/users/{id}/reset-mfa", post(reset_mfa_admin))
        .route("/admin/v1/users/{id}/riwayat-peran", get(role_history))
        .route("/v1/users/{id}/riwayat-peran", get(role_history))
        .route(
            "/admin/v1/users/{id}/permissions",
            get(list_user_perms).post(grant_user_perm),
        )
        .route(
            "/v1/users/{id}/permissions",
            get(list_user_perms).post(grant_user_perm),
        )
        .route(
            "/admin/v1/users/{id}/permissions/{izin}",
            delete(revoke_user_perm),
        )
        .route(
            "/v1/users/{id}/permissions/{izin}",
            delete(revoke_user_perm),
        )
        .route("/admin/v1/roles", get(list_roles))
        .route("/v1/roles", get(list_roles))
        .route("/admin/v1/roles/{id}/permissions", put(set_role_perms))
        .route("/v1/roles/{id}/permissions", put(set_role_perms))
        .route("/admin/v1/permissions", get(list_permissions))
        .route("/v1/permissions", get(list_permissions))
        .layer(axum::middleware::from_fn_with_state(cfg.clone(), client_key_middleware))
        .with_state(cfg)
}
