//! Public authentication & JWKS routes (14 `/v1/auth/*` + `/v1/auth/me/aktivitas` + `/.well-known/jwks.json`)
//! with live login (bcrypt cost 12 + dummy verify + lockout), MFA challenge (`aud="garda-mfa"`),
//! email password-reset & activation, Google OIDC PKCE SSO, atomic refresh rotation (reuse detection),
//! logout/session revocation (PG + Redis), and GeoIP/UA session enrichment.

use axum::extract::{Extension, Path};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::Utc;
use geoip::{GeoIpAdapter, parse_user_agent};
use http::{HeaderMap, Method, header};
use http_core::{ApiError, AuthMode, ClientIp, LimitedJson, ProblemCode, RateScope, RoutePolicy, RouteTable};
use identity::validate_password_policy;
use kernel::{Principal, TokenClaims};
use rand::RngCore;
use security::jwt::{DEFAULT_ACCESS_TTL_SECS, DEFAULT_API_AUDIENCE, DEFAULT_ISSUER, DEFAULT_MFA_CHALLENGE_TTL_SECS};
use security::password::{dummy_verify, hash_password, verify_password};
use security::sha256_hex;
use security::totp::{decode_stored_secret, verify_totp};
use serde::Deserialize;
use serde_json::{Value, json};
use sso_oidc::generate_pkce_pair;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const AUTH_ROUTE_SPECS: &[(Method, &str, AuthMode, RateScope, &str)] = &[
    (Method::POST, "/v1/auth/login", AuthMode::Public, RateScope::AuthCredentialsIp, "Login email & kata sandi"),
    (Method::POST, "/v1/auth/refresh", AuthMode::Public, RateScope::GlobalIp, "Rotasi refresh token"),
    (Method::POST, "/v1/auth/forgot-password", AuthMode::Public, RateScope::AuthCredentialsIp, "Permintaan reset kata sandi"),
    (Method::POST, "/v1/auth/reset-password", AuthMode::Public, RateScope::AuthCredentialsIp, "Reset kata sandi dengan token"),
    (Method::POST, "/v1/auth/aktivasi", AuthMode::Public, RateScope::AuthCredentialsIp, "Aktivasi undangan akun"),
    (Method::POST, "/v1/auth/mfa/validate", AuthMode::MfaChallenge, RateScope::AuthCredentialsIp, "Validasi TOTP / kode cadangan"),
    (Method::GET, "/v1/auth/sso/status", AuthMode::Public, RateScope::GlobalIp, "Status SSO Google"),
    (Method::POST, "/v1/auth/sso/google/authorize", AuthMode::Public, RateScope::AuthSsoIp, "Mulai alur OIDC PKCE Google"),
    (Method::POST, "/v1/auth/sso/google/callback", AuthMode::Public, RateScope::AuthSsoIp, "Callback OIDC Google"),
    (Method::POST, "/v1/auth/logout", AuthMode::Bearer, RateScope::UserOrIp, "Cabut sesi saat ini"),
    (Method::POST, "/v1/auth/logout-all", AuthMode::Bearer, RateScope::UserOrIp, "Cabut seluruh sesi pengguna"),
    (Method::GET, "/v1/auth/sessions", AuthMode::Bearer, RateScope::UserOrIp, "Daftar sesi aktif"),
    (Method::DELETE, "/v1/auth/sessions/{id}", AuthMode::Bearer, RateScope::UserOrIp, "Cabut satu sesi milik sendiri"),
    (Method::POST, "/v1/auth/sessions/revoke-others", AuthMode::Bearer, RateScope::UserOrIp, "Cabut sesi lain selain saat ini"),
    (Method::GET, "/v1/auth/me/aktivitas", AuthMode::Bearer, RateScope::UserOrIp, "Riwayat aktivitas akun sendiri"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, auth_mode, rate_scope, _) in AUTH_ROUTE_SPECS {
        let mut policy = RoutePolicy::default_public(*path);
        policy.auth_mode = *auth_mode;
        policy.rate_scope = *rate_scope;
        table.insert(method.clone(), policy)?;
    }
    let mut jwks = RoutePolicy::default_public("/.well-known/jwks.json");
    jwks.allow_public_cache = true;
    table.insert(Method::GET, jwks)?;
    Ok(())
}

fn new_opaque_token() -> String {
    let mut buf = [0u8; 32];
    rand::rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Debug, Deserialize)]
struct LoginReq {
    email: String,
    password: String,
}

#[derive(Debug, Deserialize)]
struct RefreshReq {
    refresh_token: String,
}

async fn login_handler(
    deps: Option<Extension<G1LiveDeps>>,
    client_ip: Option<Extension<ClientIp>>,
    LimitedJson(body): LimitedJson<LoginReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let (Some(domain), Some(auth_ops), Some(jwt)) = (live.domain, live.auth_ops, live.jwt) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };

    let email_norm = body.email.trim().to_ascii_lowercase();
    let email_hash = sha256_hex(email_norm.as_bytes());

    match auth_ops.check_lockout_remaining_secs(&email_hash).await {
        Ok(Some(wait)) => return ApiError::rate_limited(wait).into_response(),
        Ok(None) => {}
        Err(err) => {
            tracing::warn!(error = %err, "gagal memeriksa lockout login");
        }
    }

    let user = match domain.find_user_for_login(&email_norm).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            // Constant-time dummy bcrypt check to prevent email enumeration timing leaks.
            dummy_verify(&body.password);
            let _ = auth_ops.record_failed_login(&email_hash).await;
            return ApiError::new(ProblemCode::Unauthorized, "email atau kata sandi salah").into_response();
        }
        Err(e) => return http_core::internal_error("auth", e),
    };

    if !verify_password(&body.password, &user.password_hash) {
        let _ = auth_ops.record_failed_login(&email_hash).await;
        return ApiError::new(ProblemCode::Unauthorized, "email atau kata sandi salah").into_response();
    }

    let _ = auth_ops.clear_lockout(&email_hash).await;
    let uid = user.id;
    let nama = user.nama;
    let email = user.email;
    let role = user.role;
    let wajib_ganti = user.wajib_ganti_password;
    let wajib_setup_mfa = user.mfa_wajib && !user.mfa_aktif;
    let org = user.lembaga;
    let kab = user.kabupaten_kode;

    // Enforce MFA challenge when user has MFA active — never bypass TOTP on login!
    if user.mfa_aktif {
        let mfa_token = match jwt.issue_mfa_challenge_token(uid.to_string(), &role, "password") {
            Ok(t) => t,
            Err(e) => return http_core::internal_error("auth", e),
        };
        return Json(json!({
            "code": "OK",
            "message": "Verifikasi MFA diperlukan",
            "data": {
                "mfa_required": true,
                "mfa_token": mfa_token,
                "expires_in": DEFAULT_MFA_CHALLENGE_TTL_SECS
            }
        }))
        .into_response();
    }

    let perms = domain.effective_permissions(uid, &role).await.unwrap_or_default();
    let raw_refresh = new_opaque_token();
    let refresh_hash = sha256_hex(raw_refresh.as_bytes());
    let ip_str = client_ip.as_ref().map(|Extension(c)| c.0.as_str());

    let family_id = match auth_ops
        .create_session_with_audit(uid, &nama, &email, &role, &refresh_hash, ip_str, None, 24)
        .await
    {
        Ok(fid) => fid,
        Err(e) => return http_core::internal_error("auth", e),
    };

    let now = Utc::now().timestamp();
    let claims = TokenClaims {
        user_id: uid.to_string(),
        role: role.clone(),
        permissions: perms.clone(),
        wajib_ganti_password: wajib_ganti,
        wajib_setup_mfa,
        sid: Some(family_id.to_string()),
        metode_login: Some("password".into()),
        name: Some(nama.clone()),
        email: Some(email.clone()),
        org,
        kab,
        imp: None,
        iss: DEFAULT_ISSUER.into(),
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    };
    let access_token = match jwt.sign(&claims) {
        Ok(t) => t,
        Err(e) => return http_core::internal_error("auth", e),
    };

    Json(json!({
        "code": "OK",
        "message": "Login berhasil",
        "data": {
            "access_token": access_token,
            "refresh_token": raw_refresh,
            "token_type": "Bearer",
            "expires_in": DEFAULT_ACCESS_TTL_SECS,
            "user": {
                "id": uid.to_string(),
                "nama": nama,
                "email": email,
                "role": role,
                "permissions": perms,
                "wajib_ganti_password": wajib_ganti
            }
        }
    }))
    .into_response()
}

async fn refresh_handler(
    deps: Option<Extension<G1LiveDeps>>,
    LimitedJson(body): LimitedJson<RefreshReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let (Some(domain), Some(auth_ops), Some(jwt)) = (live.domain, live.auth_ops, live.jwt) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };

    let old_hash = sha256_hex(body.refresh_token.as_bytes());
    let new_raw = new_opaque_token();
    let new_hash = sha256_hex(new_raw.as_bytes());

    let rot = match auth_ops.rotate_refresh_token(&old_hash, &new_hash, 24).await {
        Ok(r) => r,
        Err(e) => {
            let code = match e {
                kernel::KernelError::Unauthorized(_) => ProblemCode::Unauthorized,
                _ => ProblemCode::InternalError,
            };
            return ApiError::new(code, e.to_string()).into_response();
        }
    };

    let me = match domain.get_me(&rot.user_id.to_string()).await {
        Ok(Some(v)) => v,
        _ => return ApiError::new(ProblemCode::Unauthorized, "pengguna tidak aktif").into_response(),
    };
    let role = me["role"].as_str().unwrap_or_default().to_string();
    let perms = domain.effective_permissions(rot.user_id, &role).await.unwrap_or_default();
    let now = Utc::now().timestamp();
    let claims = TokenClaims {
        user_id: rot.user_id.to_string(),
        role,
        permissions: perms,
        wajib_ganti_password: me["wajib_ganti_password"].as_bool().unwrap_or(false),
        wajib_setup_mfa: me["mfa_wajib"].as_bool().unwrap_or(false)
            && !me["mfa_aktif"].as_bool().unwrap_or(false),
        sid: Some(rot.family_id.to_string()),
        metode_login: None,
        name: me["nama"].as_str().map(ToOwned::to_owned),
        email: me["email"].as_str().map(ToOwned::to_owned),
        org: me["lembaga"].as_str().map(ToOwned::to_owned),
        kab: me["kabupaten_kode"].as_str().map(ToOwned::to_owned),
        imp: None,
        iss: DEFAULT_ISSUER.into(),
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    };
    match jwt.sign(&claims) {
        Ok(access_token) => Json(json!({
            "code": "OK",
            "data": {
                "access_token": access_token,
                "refresh_token": new_raw,
                "token_type": "Bearer",
                "expires_in": DEFAULT_ACCESS_TTL_SECS
            }
        }))
        .into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

async fn logout_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    if let Some(ref sid) = p.session_id {
        if let Some(ref r) = live.redis {
            r.mark_session_revoked(sid, DEFAULT_ACCESS_TTL_SECS as u64).await;
        }
        if let (Some(auth_ops), Ok(fid), Ok(uid)) =
            (&live.auth_ops, Uuid::parse_str(sid), Uuid::parse_str(&p.user_id))
        {
            let _ = auth_ops.revoke_family(fid, Some(uid)).await;
        }
    }
    Json(json!({ "code": "OK", "message": "Logout berhasil" })).into_response()
}

async fn logout_all_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    if let (Some(auth_ops), Ok(uid)) = (&live.auth_ops, Uuid::parse_str(&p.user_id))
        && let Ok(fids) = auth_ops.revoke_all_for_user(uid, None).await
        && let Some(ref r) = live.redis
    {
        for fid in fids {
            r.mark_session_revoked(&fid.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
        }
    }
    Json(json!({ "code": "OK", "message": "Seluruh sesi berhasil dicabut" })).into_response()
}

pub(crate) fn enrich_sessions(data: &mut [Value], geoip: Option<&GeoIpAdapter>) {
    for item in data.iter_mut() {
        if let Some(obj) = item.as_object_mut() {
            if let Some(ua) = obj.get("user_agent").and_then(|v| v.as_str()) {
                let parsed = parse_user_agent(ua);
                obj.insert("browser".into(), json!(parsed.browser));
                obj.insert("os".into(), json!(parsed.os));
                obj.insert("device_type".into(), json!(parsed.device));
            }
            if let (Some(g), Some(ip)) = (geoip, obj.get("ip").and_then(|v| v.as_str()))
                && let Some(loc) = g.lookup_str(ip)
            {
                obj.insert("country".into(), json!(loc.country));
                obj.insert("city".into(), json!(loc.city));
            }
        }
    }
}

async fn list_sessions_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let Some(repo) = live.domain else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    match repo.list_my_sessions(&p.user_id).await {
        Ok(mut data) => {
            enrich_sessions(&mut data, live.geoip.as_deref());
            Json(json!({ "code": "OK", "data": data })).into_response()
        }
        Err(e) => http_core::internal_error("auth", e),
    }
}

async fn revoke_one_session_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    Path(id): Path<String>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let (Ok(fid), Ok(uid)) = (Uuid::parse_str(&id), Uuid::parse_str(&p.user_id)) else {
        return ApiError::new(ProblemCode::ValidationFailed, "ID sesi bukan UUID valid").into_response();
    };
    if let Some(ref auth_ops) = live.auth_ops {
        let _ = auth_ops.revoke_family(fid, Some(uid)).await;
    }
    if let Some(ref r) = live.redis {
        r.mark_session_revoked(&id, DEFAULT_ACCESS_TTL_SECS as u64).await;
    }
    Json(json!({ "code": "OK", "message": "Sesi berhasil dicabut" })).into_response()
}

async fn revoke_others_handler(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let except = p.session_id.as_deref().and_then(|s| Uuid::parse_str(s).ok());
    if let (Some(auth_ops), Ok(uid)) = (&live.auth_ops, Uuid::parse_str(&p.user_id))
        && let Ok(fids) = auth_ops.revoke_all_for_user(uid, except).await
        && let Some(ref r) = live.redis
    {
        for fid in fids {
            r.mark_session_revoked(&fid.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
        }
    }
    Json(json!({ "code": "OK", "message": "Sesi lain berhasil dicabut" })).into_response()
}

async fn jwks_handler() -> Json<Value> {
    Json(json!({ "keys": [] }))
}

async fn sso_status_handler(deps: Option<Extension<G1LiveDeps>>) -> Json<Value> {
    let enabled = deps
        .and_then(|Extension(d)| d.sso)
        .is_some_and(|s| s.is_enabled());
    Json(json!({
        "enabled": enabled,
        "provider": "google"
    }))
}

#[derive(Debug, Deserialize)]
struct ForgotPasswordReq {
    email: String,
}

async fn forgot_password_handler(
    deps: Option<Extension<G1LiveDeps>>,
    LimitedJson(body): LimitedJson<ForgotPasswordReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let Some(auth_ops) = live.auth_ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let email_norm = body.email.trim().to_ascii_lowercase();
    if !email_norm.contains('@') {
        return ApiError::new(ProblemCode::ValidationFailed, "format email tidak valid").into_response();
    }
    let raw_token = new_opaque_token();
    let token_hash = sha256_hex(raw_token.as_bytes());
    // Anti-enumeration: always return uniform 200 regardless of whether email exists.
    match auth_ops.create_password_reset_token(&email_norm, &token_hash, 60).await {
        Ok(Some((_uid, nama, email_val))) => {
            if let Some(ref email_adapter) = live.email
                && let Err(e) = email_adapter.send_password_reset(&email_val, &nama, &raw_token).await
            {
                tracing::error!(error = %e, "gagal mengirim email reset kata sandi");
            }
        }
        Ok(None) => {}
        Err(err) => {
            tracing::error!(error = %err, "gagal membuat token reset kata sandi");
        }
    }
    Json(json!({
        "code": "OK",
        "message": "Jika alamat email terdaftar, tautan reset kata sandi telah dikirim."
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct ResetPasswordReq {
    token: String,
    new_password: String,
}

async fn reset_password_handler(
    deps: Option<Extension<G1LiveDeps>>,
    client_ip: Option<Extension<ClientIp>>,
    LimitedJson(body): LimitedJson<ResetPasswordReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let Some(auth_ops) = live.auth_ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    if body.token.trim().is_empty() {
        return ApiError::new(ProblemCode::ValidationFailed, "token reset wajib diisi").into_response();
    }
    if let Err(e) = validate_password_policy(&body.new_password) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let new_hash = match hash_password(&body.new_password) {
        Ok(h) => h,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let token_hash = sha256_hex(body.token.trim().as_bytes());
    let ip_str = client_ip.as_ref().map(|Extension(c)| c.0.as_str());
    match auth_ops.consume_password_reset_token_tx(&token_hash, &new_hash, ip_str).await {
        Ok((_uid, fids)) => {
            if let Some(ref r) = live.redis {
                for fid in fids {
                    r.mark_session_revoked(&fid.to_string(), DEFAULT_ACCESS_TTL_SECS as u64).await;
                }
            }
            Json(json!({ "code": "OK", "message": "Kata sandi berhasil direset. Silakan masuk kembali." })).into_response()
        }
        Err(kernel::KernelError::Unauthorized(msg)) => ApiError::new(ProblemCode::Unauthorized, msg).into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

#[derive(Debug, Deserialize)]
struct AktivasiReq {
    token: String,
    password: String,
}

async fn aktivasi_handler(
    deps: Option<Extension<G1LiveDeps>>,
    client_ip: Option<Extension<ClientIp>>,
    LimitedJson(body): LimitedJson<AktivasiReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    let Some(auth_ops) = live.auth_ops else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response();
    };
    if body.token.trim().is_empty() {
        return ApiError::new(ProblemCode::ValidationFailed, "token aktivasi wajib diisi").into_response();
    }
    if let Err(e) = validate_password_policy(&body.password) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let pw_hash = match hash_password(&body.password) {
        Ok(h) => h,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    let token_hash = sha256_hex(body.token.trim().as_bytes());
    let ip_str = client_ip.as_ref().map(|Extension(c)| c.0.as_str());
    match auth_ops.activate_invitation_tx(&token_hash, &pw_hash, ip_str).await {
        Ok(_) => Json(json!({ "code": "OK", "message": "Akun berhasil diaktifkan. Silakan login." })).into_response(),
        Err(kernel::KernelError::Unauthorized(msg)) => ApiError::new(ProblemCode::Unauthorized, msg).into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

#[derive(Debug, Deserialize)]
struct MfaValidateReq {
    mfa_token: Option<String>,
    code: String,
}

/// Open the sealed TOTP secret. A failure here is a server fault, not a wrong code, so it is logged.
fn open_totp_secret(kr: &security::keyring::Keyring, sealed: &str, uid: Uuid) -> Option<Vec<u8>> {
    let plain = kr
        .open(sealed)
        .inspect_err(|e| tracing::error!(error = %e, user_id = %uid, "rahasia MFA tidak dapat dibuka"))
        .ok()?;
    let secret = decode_stored_secret(&plain);
    if secret.is_none() {
        tracing::error!(user_id = %uid, "format rahasia MFA tidak dikenal");
    }
    secret
}

/// Hashes under which a backup code may be stored: this API hashes the lowercase code alone; the former
/// Go API hashed `<user id>:<CODE without dashes>`, with the pre-UUID id for codes older than migration 110.
fn backup_code_hashes(uid: Uuid, legacy_id: Option<&str>, code: &str) -> Vec<String> {
    let normalized: String = code
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .collect::<String>()
        .to_ascii_uppercase();
    let mut hashes = vec![
        sha256_hex(code.to_ascii_lowercase().as_bytes()),
        sha256_hex(format!("{uid}:{normalized}").as_bytes()),
    ];
    if let Some(id) = legacy_id {
        hashes.push(sha256_hex(format!("{id}:{normalized}").as_bytes()));
    }
    hashes
}

async fn mfa_validate_handler(
    deps: Option<Extension<G1LiveDeps>>,
    client_ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<MfaValidateReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let (Some(domain), Some(auth_ops), Some(jwt), Some(kr)) =
        (live.domain, live.auth_ops, live.jwt, live.keyring)
    else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let raw_mfa_tok = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or(body.mfa_token);
    let Some(mfa_tok) = raw_mfa_tok else {
        return ApiError::new(ProblemCode::Unauthorized, "token tantangan MFA tidak ditemukan").into_response();
    };
    let claims = match jwt.verify_mfa_challenge(&mfa_tok) {
        Ok(c) => c,
        // The web recognises "masuk ulang" and sends the user back to the password step.
        Err(e) => {
            tracing::info!(error = %e, "token tantangan MFA ditolak");
            return ApiError::new(ProblemCode::Unauthorized, "sesi verifikasi berakhir, silakan masuk ulang")
                .into_response();
        }
    };
    let Ok(uid) = Uuid::parse_str(&claims.user_id) else {
        return ApiError::new(ProblemCode::Unauthorized, "identitas tantangan MFA tidak valid").into_response();
    };
    let Ok(Some((mfa_aktif, sealed_opt, last_step))) = auth_ops.get_mfa_state(uid).await else {
        return ApiError::new(ProblemCode::Unauthorized, "akun MFA tidak ditemukan").into_response();
    };
    if !mfa_aktif {
        return ApiError::new(ProblemCode::Unauthorized, "MFA tidak aktif pada akun ini").into_response();
    }

    let code_trimmed = body.code.trim();
    let mut verified = false;
    if code_trimmed.len() == 6 && code_trimmed.bytes().all(|b| b.is_ascii_digit())
        && let Some(sealed) = sealed_opt
        && let Some(secret_bytes) = open_totp_secret(&kr, &sealed, uid)
        && let Some(step) = verify_totp(&secret_bytes, code_trimmed, Utc::now().timestamp(), last_step)
        && auth_ops.record_mfa_step(uid, step).await.unwrap_or(false)
    {
        verified = true;
    }
    if !verified {
        let legacy_id = auth_ops.legacy_user_id(uid).await.unwrap_or_else(|e| {
            tracing::warn!(error = %e, "gagal membaca ID lama pengguna untuk kode cadangan");
            None
        });
        for code_hash in backup_code_hashes(uid, legacy_id.as_deref(), code_trimmed) {
            if auth_ops.consume_backup_code(uid, &code_hash).await.unwrap_or(false) {
                verified = true;
                break;
            }
        }
    }
    if !verified {
        return ApiError::new(ProblemCode::Unauthorized, "kode OTP atau kode cadangan tidak valid").into_response();
    }

    let me = match domain.get_me(&uid.to_string()).await {
        Ok(Some(v)) => v,
        _ => return ApiError::new(ProblemCode::Unauthorized, "pengguna tidak aktif").into_response(),
    };
    let nama = me["nama"].as_str().unwrap_or_default().to_string();
    let email = me["email"].as_str().unwrap_or_default().to_string();
    let role = me["role"].as_str().unwrap_or_default().to_string();
    let wajib_ganti = me["wajib_ganti_password"].as_bool().unwrap_or(false);
    let org = me["lembaga"].as_str().map(ToOwned::to_owned);
    let kab = me["kabupaten_kode"].as_str().map(ToOwned::to_owned);
    let perms = domain.effective_permissions(uid, &role).await.unwrap_or_default();

    let raw_refresh = new_opaque_token();
    let refresh_hash = sha256_hex(raw_refresh.as_bytes());
    let ip_str = client_ip.as_ref().map(|Extension(c)| c.0.as_str());
    let ua_str = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    let family_id = match auth_ops
        .create_session_with_audit(uid, &nama, &email, &role, &refresh_hash, ip_str, ua_str, 24)
        .await
    {
        Ok(fid) => fid,
        Err(e) => return http_core::internal_error("auth", e),
    };

    let now = Utc::now().timestamp();
    let out_claims = TokenClaims {
        user_id: uid.to_string(),
        role: role.clone(),
        permissions: perms.clone(),
        wajib_ganti_password: wajib_ganti,
        wajib_setup_mfa: false,
        sid: Some(family_id.to_string()),
        metode_login: claims.metode_login.or_else(|| Some("password".into())),
        name: Some(nama.clone()),
        email: Some(email.clone()),
        org,
        kab,
        imp: None,
        iss: DEFAULT_ISSUER.into(),
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    };
    match jwt.sign(&out_claims) {
        Ok(access_token) => Json(json!({
            "code": "OK",
            "message": "Verifikasi MFA berhasil",
            "data": {
                "access_token": access_token,
                "refresh_token": raw_refresh,
                "token_type": "Bearer",
                "expires_in": DEFAULT_ACCESS_TTL_SECS,
                "user": {
                    "id": uid.to_string(),
                    "nama": nama,
                    "email": email,
                    "role": role,
                    "permissions": perms,
                    "wajib_ganti_password": wajib_ganti
                }
            }
        }))
        .into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

async fn sso_google_authorize_handler(deps: Option<Extension<G1LiveDeps>>) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter SSO belum di-wire").into_response();
    };
    let (Some(sso), Some(auth_ops)) = (live.sso, live.auth_ops) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter SSO belum di-wire").into_response();
    };
    if !sso.is_enabled() {
        return ApiError::new(ProblemCode::Conflict, "SSO Google belum diaktifkan").into_response();
    }
    let pkce = generate_pkce_pair();
    let authorize_url = match sso.build_authorize_url(&pkce) {
        Ok(u) => u,
        Err(e) => return ApiError::new(ProblemCode::Conflict, e.to_string()).into_response(),
    };
    let state_hash = sha256_hex(pkce.state.as_bytes());
    let binding_hash = sha256_hex(pkce.nonce.as_bytes());
    if let Err(e) = auth_ops
        .create_sso_state(&state_hash, &binding_hash, "google", &pkce.nonce, &pkce.code_verifier, 10)
        .await
    {
        return http_core::internal_error("auth", e);
    }
    Json(json!({
        "code": "OK",
        "data": {
            "authorize_url": authorize_url,
            "state": pkce.state
        }
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct SsoCallbackReq {
    code: String,
    state: String,
}

async fn sso_google_callback_handler(
    deps: Option<Extension<G1LiveDeps>>,
    client_ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<SsoCallbackReq>,
) -> Response {
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter SSO belum di-wire").into_response();
    };
    let (Some(sso), Some(auth_ops), Some(domain), Some(jwt)) =
        (live.sso, live.auth_ops, live.domain, live.jwt)
    else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter SSO belum di-wire").into_response();
    };
    if !sso.is_enabled() {
        return ApiError::new(ProblemCode::Conflict, "SSO Google belum diaktifkan").into_response();
    }
    let state_hash = sha256_hex(body.state.trim().as_bytes());
    let Some((nonce, code_verifier)) = auth_ops.consume_sso_state(&state_hash).await.ok().flatten() else {
        return ApiError::new(ProblemCode::Unauthorized, "state SSO tidak valid atau kedaluwarsa").into_response();
    };
    let guser = match sso.exchange_code(body.code.trim(), &code_verifier, &nonce).await {
        Ok(u) => u,
        Err(e) => return ApiError::new(ProblemCode::Unauthorized, e.to_string()).into_response(),
    };
    let Some((uid, nama, email, role, wajib_ganti, mfa_aktif, mfa_wajib, org, kab)) =
        auth_ops.find_user_for_sso(&guser.email).await.ok().flatten()
    else {
        return ApiError::new(ProblemCode::Forbidden, "akun Google tidak terdaftar atau nonaktif").into_response();
    };
    let _ = auth_ops.link_sso_subject(uid, "google", &guser.subject).await;

    if mfa_aktif {
        let mfa_token = match jwt.issue_mfa_challenge_token(uid.to_string(), &role, "sso_google") {
            Ok(t) => t,
            Err(e) => return http_core::internal_error("auth", e),
        };
        return Json(json!({
            "code": "OK",
            "message": "Verifikasi MFA diperlukan",
            "data": {
                "mfa_required": true,
                "mfa_token": mfa_token,
                "expires_in": DEFAULT_MFA_CHALLENGE_TTL_SECS
            }
        }))
        .into_response();
    }

    let perms = domain.effective_permissions(uid, &role).await.unwrap_or_default();
    let raw_refresh = new_opaque_token();
    let refresh_hash = sha256_hex(raw_refresh.as_bytes());
    let ip_str = client_ip.as_ref().map(|Extension(c)| c.0.as_str());
    let ua_str = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    let family_id = match auth_ops
        .create_session_with_audit(uid, &nama, &email, &role, &refresh_hash, ip_str, ua_str, 24)
        .await
    {
        Ok(fid) => fid,
        Err(e) => return http_core::internal_error("auth", e),
    };
    let now = Utc::now().timestamp();
    let claims = TokenClaims {
        user_id: uid.to_string(),
        role: role.clone(),
        permissions: perms.clone(),
        wajib_ganti_password: wajib_ganti,
        wajib_setup_mfa: mfa_wajib && !mfa_aktif,
        sid: Some(family_id.to_string()),
        metode_login: Some("sso_google".into()),
        name: Some(nama.clone()),
        email: Some(email.clone()),
        org,
        kab,
        imp: None,
        iss: DEFAULT_ISSUER.into(),
        aud: vec![DEFAULT_API_AUDIENCE.into()],
        exp: now + DEFAULT_ACCESS_TTL_SECS,
        iat: Some(now),
        jti: Some(Uuid::new_v4().to_string()),
    };
    match jwt.sign(&claims) {
        Ok(access_token) => Json(json!({
            "code": "OK",
            "message": "Login SSO berhasil",
            "data": {
                "access_token": access_token,
                "refresh_token": raw_refresh,
                "token_type": "Bearer",
                "expires_in": DEFAULT_ACCESS_TTL_SECS,
                "user": {
                    "id": uid.to_string(),
                    "nama": nama,
                    "email": email,
                    "role": role,
                    "permissions": perms,
                    "wajib_ganti_password": wajib_ganti
                }
            }
        }))
        .into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

async fn list_my_activity(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk aktivitas belum di-wire").into_response();
    };
    match repo.list_my_activity(&p.user_id, 50).await {
        Ok(data) => Json(json!({ "code": "OK", "data": data })).into_response(),
        Err(e) => http_core::internal_error("auth", e),
    }
}

pub fn routes() -> Router {
    Router::new()
        .route("/.well-known/jwks.json", get(jwks_handler))
        .route("/v1/auth/login", post(login_handler))
        .route("/v1/auth/refresh", post(refresh_handler))
        .route("/v1/auth/forgot-password", post(forgot_password_handler))
        .route("/v1/auth/reset-password", post(reset_password_handler))
        .route("/v1/auth/aktivasi", post(aktivasi_handler))
        .route("/v1/auth/mfa/validate", post(mfa_validate_handler))
        .route("/v1/auth/sso/status", get(sso_status_handler))
        .route("/v1/auth/sso/google/authorize", post(sso_google_authorize_handler))
        .route("/v1/auth/sso/google/callback", post(sso_google_callback_handler))
        .route("/v1/auth/logout", post(logout_handler))
        .route("/v1/auth/logout-all", post(logout_all_handler))
        .route("/v1/auth/sessions", get(list_sessions_handler))
        .route("/v1/auth/sessions/{id}", delete(revoke_one_session_handler))
        .route("/v1/auth/sessions/revoke-others", post(revoke_others_handler))
        .route("/v1/auth/me/aktivitas", get(list_my_activity))
}
