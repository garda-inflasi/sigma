//! Acting as another account (`/v1/auth/impersonation/*`). The rules are in `postgres_primary::impersonasi_ops`;
//! here a caller's session is exchanged for the one of the target account, and back.

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderMap, Method};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode, RoutePolicy, RouteTable, coded_error};
use kernel::{ImpersonatedBy, ImpersonationClaim, KernelError, Principal, TokenClaims};
use postgres_primary::PgDomainRepo;
use postgres_primary::impersonasi_ops::{GalatImpersonasi, Pemanggil, Permintaan, SesiImpersonasi};
use security::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::new_opaque_token;
use crate::live::G1LiveDeps;
use crate::sesi::{REFRESH_TTL_HOURS, asal, claims_for, mark_revoked, sid};

/// Open to every signed-in account: who may act as whom is a policy, not a permission.
pub const IMPERSONATION_ROUTE_SPECS: &[(Method, &str, Option<&str>, &str)] = &[
    (Method::GET, "/v1/auth/impersonation/targets", None, "Daftar akun sasaran yang boleh di-impersonasi"),
    (Method::POST, "/v1/auth/impersonation/start", None, "Mulai atau ganti impersonasi menurut kebijakan"),
    (Method::POST, "/v1/auth/impersonation/stop", None, "Akhiri impersonasi & pulihkan sesi pelaku asli"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, perm, _) in IMPERSONATION_ROUTE_SPECS {
        let mut policy = RoutePolicy::bearer(*path);
        policy.required_permission = perm.map(ToOwned::to_owned);
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

fn refusal(error: GalatImpersonasi) -> Response {
    use GalatImpersonasi as G;
    let (kind, code, text) = match error {
        G::Nonaktif => (ProblemCode::Forbidden, "IMPERSONASI_NONAKTIF", "Impersonasi sedang dinonaktifkan"),
        G::Ditolak => {
            (ProblemCode::Forbidden, "IMPERSONASI_DITOLAK", "Anda tidak berhak masuk sebagai akun atau peran ini")
        }
        G::AlasanWajib => (ProblemCode::ValidationFailed, "ALASAN_WAJIB", "Alasan impersonasi wajib diisi"),
        G::AlasanTerlaluPanjang => {
            (ProblemCode::ValidationFailed, "VALIDATION_FAILED", "Alasan maksimal 500 karakter")
        }
        G::SasaranWajib => (ProblemCode::ValidationFailed, "VALIDATION_FAILED", "Pilih akun atau peran sasaran"),
        G::SasaranTidakAda => {
            (ProblemCode::NotFound, "TARGET_TIDAK_ADA", "Akun sasaran tidak ditemukan atau tidak aktif")
        }
        G::SasaranAmbigu => (
            ProblemCode::Conflict,
            "TARGET_AMBIGU",
            "Ada lebih dari satu akun berperan ini, pilih salah satu akun",
        ),
        G::TidakBerjalan => {
            (ProblemCode::ValidationFailed, "TIDAK_ADA_IMPERSONASI", "Sesi ini bukan sesi impersonasi")
        }
        G::KebijakanTidakValid(_) | G::VersiBerubah(_) => {
            return http_core::internal_error("impersonation", "galat kebijakan di luar rute kebijakan");
        }
        G::Sistem(e) => return http_core::map_kernel_error(e),
    };
    coded_error(kind, code, text, None)
}

/// The request's account and session; `None` when the `imp` claim is malformed.
pub(crate) fn pemanggil(p: &Principal) -> Option<Pemanggil> {
    let impersonasi = match &p.impersonation {
        Some(imp) => Some(Uuid::parse_str(&imp.id).ok()?),
        None => None,
    };
    Some(Pemanggil { user_id: Uuid::parse_str(&p.user_id).ok()?, sid: sid(p), impersonasi })
}

/// Token of the target account that also names who is really acting. It never outlives the impersonation.
pub(crate) async fn impersonation_claims(domain: &PgDomainRepo, me: &Value, rec: &SesiImpersonasi) -> TokenClaims {
    let mut claims = claims_for(domain, rec.sasaran_id, me, rec.family_id).await;
    // The forced steps belong to the owner of the account, who is not the one acting.
    claims.wajib_ganti_password = false;
    claims.wajib_setup_mfa = false;
    claims.metode_login = Some("impersonation".into());
    if let Some(end) = rec.kedaluwarsa {
        claims.exp = claims.exp.min(end.timestamp());
    }
    claims.imp = Some(ImpersonationClaim {
        id: rec.id.to_string(),
        by: ImpersonatedBy {
            user_id: rec.pelaku_id.to_string(),
            name: rec.pelaku_nama.clone(),
            email: rec.pelaku_email.clone(),
            role: rec.pelaku_peran.clone(),
        },
        started_at: rec.mulai.timestamp(),
    });
    claims
}

fn unwired() -> Response {
    ApiError::new(ProblemCode::ServiceUnavailable, "adapter impersonasi belum di-wire").into_response()
}

fn unauthenticated() -> Response {
    ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response()
}

async fn list_targets(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(caller) = principal.and_then(|Extension(p)| pemanggil(&p)) else { return unauthenticated() };
    let Some(auth) = deps.and_then(|Extension(d)| d.auth_ops) else { return unwired() };
    match auth.impersonation_targets(caller).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::map_kernel_error(e),
    }
}

#[derive(Debug, Deserialize)]
struct StartReq {
    target_pengguna_id: Option<Uuid>,
    target_peran: Option<String>,
    alasan: Option<String>,
}

async fn start(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<StartReq>,
) -> Response {
    let Some(caller) = principal.and_then(|Extension(p)| pemanggil(&p)) else { return unauthenticated() };
    let Some(Extension(live)) = deps else { return unwired() };
    let Some(auth) = &live.auth_ops else { return unwired() };
    let wanted = Permintaan {
        pengguna_id: body.target_pengguna_id,
        peran: body.target_peran.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()),
        alasan: body.alasan,
    };
    let refresh = new_opaque_token();
    let hash = sha256_hex(refresh.as_bytes());
    let started = auth.start_impersonation(caller, &wanted, &hash, REFRESH_TTL_HOURS, &asal(&ip, &headers)).await;
    let (rec, replaced) = match started {
        Ok(v) => v,
        Err(e) => return refusal(e),
    };
    forget(&live, caller, replaced).await;
    answer(&live, refresh, rec.sasaran_id, rec.family_id, Some(&rec)).await
}

async fn stop(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
) -> Response {
    let Some(caller) = principal.and_then(|Extension(p)| pemanggil(&p)) else { return unauthenticated() };
    let Some(Extension(live)) = deps else { return unwired() };
    let Some(auth) = &live.auth_ops else { return unwired() };
    let refresh = new_opaque_token();
    let hash = sha256_hex(refresh.as_bytes());
    match auth.stop_impersonation(caller, &hash, REFRESH_TTL_HOURS, &asal(&ip, &headers)).await {
        Ok((rec, family)) => {
            forget(&live, caller, Some(rec.family_id)).await;
            answer(&live, refresh, rec.pelaku_id, family, None).await
        }
        Err(e) => refusal(e),
    }
}

/// Tokens of the session just left stop working at once.
async fn forget(live: &G1LiveDeps, caller: Pemanggil, session: Option<Uuid>) {
    if let Some(family) = session {
        mark_revoked(live, &[family]).await;
    }
    if let (Some(redis), Some(id)) = (&live.redis, caller.impersonasi) {
        redis.set_impersonation_status(&id.to_string(), false, 300).await;
    }
}

/// New tokens with the profile of the account now in use.
async fn answer(
    live: &G1LiveDeps,
    refresh: String,
    uid: Uuid,
    family: Uuid,
    rec: Option<&SesiImpersonasi>,
) -> Response {
    let (Some(domain), Some(jwt)) = (&live.domain, &live.jwt) else { return unwired() };
    let me = match domain.get_me(&uid.to_string()).await {
        Ok(Some(me)) => me,
        Ok(None) => return http_core::map_kernel_error(KernelError::NotFound("akun tidak ditemukan".into())),
        Err(e) => return http_core::map_kernel_error(e),
    };
    let claims = match rec {
        Some(rec) => impersonation_claims(domain, &me, rec).await,
        None => claims_for(domain, uid, &me, family).await,
    };
    match jwt.sign(&claims) {
        Ok(access) => {
            let mut data = json!({ "access_token": access, "refresh_token": refresh, "user": me });
            if let Some(rec) = rec {
                data["impersonasi"] = rec.meta();
            }
            Json(json!({ "code": "OK", "data": data })).into_response()
        }
        Err(e) => http_core::internal_error("impersonation", e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/auth/impersonation/targets", get(list_targets))
        .route("/v1/auth/impersonation/start", post(start))
        .route("/v1/auth/impersonation/stop", post(stop))
}
