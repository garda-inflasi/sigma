//! Unified profile & MFA management routes (8 `/v1/auth/me*`, `/change-password`, `/mfa/*`;
//! `/v1/auth/me/aktivitas` is registered in `auth.rs` = 9 total profile endpoints), all live!

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use http::Method;
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use identity::{normalize_phone_e164, validate_password_policy};
use kernel::{Principal, TokenClaims, validate_name, validate_phone_e164};
use rand::RngCore;
use security::jwt::{DEFAULT_ACCESS_TTL_SECS, DEFAULT_API_AUDIENCE, DEFAULT_ISSUER};
use security::password::{hash_password, verify_password};
use security::qr::{build_otpauth_uri, encode_base32_nopad, render_qr_data_url, render_qr_svg};
use security::sha256_hex;
use security::totp::{encode_secret_b64, verify_totp};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::live::G1LiveDeps;

pub const PROFILE_ROUTE_SPECS: &[(Method, &str, &str)] = &[
    (Method::GET, "/v1/auth/me", "Profil & izin efektif akun pemanggil"),
    (Method::PATCH, "/v1/auth/me", "Ubah nama & nomor telepon E.164"),
    (Method::POST, "/v1/auth/change-password", "Ubah kata sandi (cek batas byte bcrypt)"),
    (Method::POST, "/v1/auth/mfa/setup", "Generate secret TOTP tersegel v1: + URI QR"),
    (Method::POST, "/v1/auth/mfa/verify", "Verifikasi OTP pertama & terbitkan kode cadangan"),
    (Method::POST, "/v1/auth/mfa/backup-codes", "Regenerasi backup codes (konfirmasi sandi)"),
    (Method::POST, "/v1/auth/mfa/disable", "Nonaktifkan MFA (konfirmasi sandi)"),
    (Method::GET, "/v1/auth/me/riwayat-sesi", "Riwayat sesi login akun sendiri"),
];

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    for (method, path, _) in PROFILE_ROUTE_SPECS {
        table.insert(method.clone(), RoutePolicy::bearer(*path))?;
    }
    Ok(())
}

fn generate_backup_codes(count: usize) -> (Vec<String>, Vec<String>) {
    let mut raw = Vec::with_capacity(count);
    let mut hashed = Vec::with_capacity(count);
    for _ in 0..count {
        let mut b = [0u8; 5];
        rand::rng().fill_bytes(&mut b);
        let code: String = b.iter().map(|v| format!("{v:02x}")).collect();
        hashed.push(sha256_hex(code.as_bytes()));
        raw.push(code);
    }
    (raw, hashed)
}

async fn get_me(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(repo) = deps.and_then(|Extension(d)| d.domain) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk profil belum di-wire").into_response();
    };
    match repo.get_me(&p.user_id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "data": data, "permissions": p.permissions })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in profile get_me");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct UpdateMeReq {
    nama: Option<String>,
    telepon: Option<String>,
}

async fn update_me(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<UpdateMeReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let nama = match body.nama.as_deref() {
        Some(n) if !n.trim().is_empty() => match validate_name("nama", n, 120) {
            Ok(v) => Some(v),
            Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
        },
        _ => None,
    };
    let phone = match body.telepon {
        Some(ref t) if !t.trim().is_empty() => match validate_phone_e164(t).or_else(|_| normalize_phone_e164(t).map_err(|e| kernel::KernelError::Validation(e.to_string()))) {
            Ok(n) => Some(n),
            Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
        },
        _ => None,
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter profil belum di-wire").into_response();
    };
    match ops.update_profile_tx(uid, nama.as_deref(), phone.as_deref()).await {
        Ok(true) => Json(json!({ "code": "OK", "message": "Profil diperbarui" })).into_response(),
        Ok(false) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in profile get_me");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
struct ChangePasswordReq {
    old_password: String,
    new_password: String,
}

async fn change_password(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<ChangePasswordReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    if let Err(e) = validate_password_policy(&body.new_password) {
        return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response();
    }
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter profil belum di-wire").into_response();
    };
    let Some(ops) = live.ops_17_21 else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter profil belum di-wire").into_response();
    };
    let Some((hash, _, _, _)) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    if !verify_password(&body.old_password, &hash) {
        return ApiError::new(ProblemCode::Unauthorized, "kata sandi lama salah").into_response();
    }
    let new_hash = match hash_password(&body.new_password) {
        Ok(h) => h,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    if let Err(e) = ops.change_password_tx(uid, &new_hash).await {
        return http_core::internal_error("profile", e);
    }

    // Go parity: issue fresh session tokens with `wajib_ganti_password: false` so callers can proceed seamlessly.
    if let (Some(domain), Some(auth_ops), Some(jwt)) = (live.domain, live.auth_ops, live.jwt)
        && let Ok(Some(me)) = domain.get_me(&uid.to_string()).await
    {
        let role = me["role"].as_str().unwrap_or(&p.role).to_string();
        let perms = domain.effective_permissions(uid, &role).await.unwrap_or_else(|_| p.permissions.clone());
        let mut rt_bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut rt_bytes);
        let rt_raw = security::totp::encode_secret_b64(&rt_bytes);
        let rt_hash = sha256_hex(rt_raw.as_bytes());
        let nama = me["nama"].as_str().unwrap_or_default().to_string();
        let email = me["email"].as_str().unwrap_or_default().to_string();
        match auth_ops
            .create_session_with_audit(uid, &nama, &email, &role, &rt_hash, None, None, 24)
            .await
        {
            Ok(fam_id) => {
                let now = Utc::now().timestamp();
                let claims = TokenClaims {
                    user_id: uid.to_string(),
                    role,
                    permissions: perms,
                    wajib_ganti_password: false,
                    wajib_setup_mfa: me["mfa_wajib"].as_bool().unwrap_or(false)
                        && !me["mfa_aktif"].as_bool().unwrap_or(false),
                    sid: Some(fam_id.to_string()),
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
                    Ok(access_token) => {
                        return Json(json!({
                            "code": "200",
                            "message": "Kata sandi berhasil diperbarui",
                            "data": {
                                "access_token": access_token,
                                "refresh_token": rt_raw,
                                "token_type": "Bearer",
                                "expires_in": DEFAULT_ACCESS_TTL_SECS
                            }
                        }))
                        .into_response();
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "gagal menandatangani token baru setelah ganti kata sandi");
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "gagal membuat sesi baru setelah ganti kata sandi");
            }
        }
    }

    Json(json!({ "code": "200", "message": "Kata sandi berhasil diperbarui" })).into_response()
}

async fn mfa_setup(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let (Some(ops), Some(kr)) = (live.ops_17_21, live.keyring) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA/keyring belum di-wire").into_response();
    };
    if let Ok(Some((_, true, _, _))) = ops.get_password_and_mfa_flags(uid).await {
        return ApiError::new(ProblemCode::Conflict, "MFA sudah aktif").into_response();
    }
    let mut secret = [0u8; 20];
    rand::rng().fill_bytes(&mut secret);
    let secret_b32 = encode_base32_nopad(&secret);
    let b64 = encode_secret_b64(&secret);
    let sealed = match kr.seal(&b64) {
        Ok(s) => s,
        Err(e) => return http_core::internal_error("profile", e),
    };
    if let Err(e) = ops.store_mfa_secret_tx(uid, &sealed).await {
        return http_core::internal_error("profile", e);
    }
    let account_label = match live.domain {
        Some(ref d) => d
            .get_me(&p.user_id)
            .await
            .ok()
            .flatten()
            .and_then(|v| v["email"].as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| p.user_id.clone()),
        None => p.user_id.clone(),
    };
    let otpauth_uri = build_otpauth_uri("GardaInflasi", &account_label, &secret);
    let qr_svg = match render_qr_svg(&otpauth_uri) {
        Ok(s) => s,
        Err(e) => return http_core::internal_error("profile", e),
    };
    let qr_data_url = match render_qr_data_url(&otpauth_uri) {
        Ok(s) => s,
        Err(e) => return http_core::internal_error("profile", e),
    };
    Json(json!({
        "code": "OK",
        "data": {
            "secret": secret_b32,
            "provisioning_uri": otpauth_uri,
            "otpauth_uri": otpauth_uri,
            "qr_svg": qr_svg,
            "qr_data_url": qr_data_url,
            "configured": true
        }
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct MfaVerifyReq { code: String }

async fn mfa_verify(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<MfaVerifyReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let (Some(ops), Some(kr)) = (live.ops_17_21, live.keyring) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA/keyring belum di-wire").into_response();
    };
    let Some((_, _, _, Some(sealed))) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::ValidationFailed, "secret MFA belum disiapkan").into_response();
    };
    let plain_b64 = match kr.open(&sealed) {
        Ok(s) => s,
        Err(e) => return http_core::internal_error("profile", e),
    };
    let Ok(secret_bytes) = base64_decode(&plain_b64) else {
        return ApiError::new(ProblemCode::InternalError, "format secret MFA tidak valid").into_response();
    };
    if verify_totp(&secret_bytes, &body.code, chrono::Utc::now().timestamp(), -1).is_none() {
        return ApiError::new(ProblemCode::Unauthorized, "kode OTP tidak valid").into_response();
    }
    let (raw_codes, hashed_codes) = generate_backup_codes(8);
    if let Err(e) = ops.activate_mfa_with_codes_tx(uid, &hashed_codes).await {
        return http_core::internal_error("profile", e);
    }
    if let (Some(ref jwt), Some(ref auth_ops), Some(ref domain)) =
        (live.jwt, live.auth_ops, live.domain)
        && let Ok(Some(me)) = domain.get_me(&p.user_id).await
    {
        let role = me["role"].as_str().unwrap_or(&p.role).to_string();
        let perms = domain
            .effective_permissions(uid, &role)
            .await
            .unwrap_or_else(|_| p.permissions.clone());
        let mut rt_bytes = [0u8; 32];
        rand::rng().fill_bytes(&mut rt_bytes);
        let rt_raw = encode_secret_b64(&rt_bytes);
        let rt_hash = sha256_hex(rt_raw.as_bytes());
        let nama = me["nama"].as_str().unwrap_or_default().to_string();
        let email = me["email"].as_str().unwrap_or_default().to_string();
        match auth_ops
            .create_session_with_audit(uid, &nama, &email, &role, &rt_hash, None, None, 24)
            .await
        {
            Ok(fam_id) => {
                let now = Utc::now().timestamp();
                let claims = TokenClaims {
                    user_id: uid.to_string(),
                    role,
                    permissions: perms,
                    wajib_ganti_password: me["wajib_ganti_password"].as_bool().unwrap_or(false),
                    wajib_setup_mfa: false,
                    sid: Some(fam_id.to_string()),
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
                    Ok(access_token) => {
                        return Json(json!({
                            "code": "OK",
                            "data": {
                                "access_token": access_token,
                                "refresh_token": rt_raw,
                                "token_type": "Bearer",
                                "expires_in": DEFAULT_ACCESS_TTL_SECS,
                                "mfa_aktif": true,
                                "kode_cadangan": raw_codes,
                                "backup_codes": raw_codes
                            }
                        }))
                        .into_response();
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "gagal menandatangani token baru setelah verifikasi MFA");
                    }
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "gagal membuat sesi baru setelah verifikasi MFA");
            }
        }
    }
    Json(json!({
        "code": "OK",
        "data": {
            "mfa_aktif": true,
            "kode_cadangan": raw_codes,
            "backup_codes": raw_codes
        }
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct PasswordConfirmReq { password: String }

async fn mfa_backup_codes(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<PasswordConfirmReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let Some((hash, _, _, _)) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    if !verify_password(&body.password, &hash) {
        return ApiError::new(ProblemCode::Unauthorized, "konfirmasi kata sandi salah").into_response();
    }
    let (raw_codes, hashed_codes) = generate_backup_codes(8);
    if let Err(e) = ops.activate_mfa_with_codes_tx(uid, &hashed_codes).await {
        return http_core::internal_error("profile", e);
    }
    Json(json!({ "code": "OK", "data": { "backup_codes": raw_codes } })).into_response()
}

async fn mfa_disable(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
    LimitedJson(body): LimitedJson<PasswordConfirmReq>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Ok(uid) = Uuid::parse_str(&p.user_id) else {
        return ApiError::new(ProblemCode::ValidationFailed, "user_id tidak valid").into_response();
    };
    let Some(ops) = deps.and_then(|Extension(d)| d.ops_17_21) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA belum di-wire").into_response();
    };
    let Some((hash, _, mfa_wajib, _)) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    if mfa_wajib {
        return ApiError::new(ProblemCode::Forbidden, "MFA wajib untuk peran Anda dan tidak dapat dinonaktifkan").into_response();
    }
    if !verify_password(&body.password, &hash) {
        return ApiError::new(ProblemCode::Unauthorized, "konfirmasi kata sandi salah").into_response();
    }
    match ops.disable_mfa_tx(uid).await {
        Ok(()) => Json(json!({ "code": "OK", "message": "MFA dinonaktifkan" })).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "internal error in profile get_me");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

async fn get_riwayat_sesi(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some(Extension(live)) = deps else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk profil belum di-wire").into_response();
    };
    let Some(repo) = live.domain else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk profil belum di-wire").into_response();
    };
    match repo.list_my_sessions(&p.user_id).await {
        Ok(mut data) => {
            crate::auth::enrich_sessions(&mut data, live.geoip.as_deref());
            Json(json!({ "code": "OK", "data": data })).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "internal error in profile get_me");
            ApiError::new(ProblemCode::InternalError, "Terjadi kesalahan internal server.").into_response()
        }
    }
}

pub(crate) fn base64_decode(s: &str) -> Result<Vec<u8>, ()> {
    let mut out = Vec::new();
    let table = |c: u8| -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = s.bytes().filter(|&b| b != b'=' && b != b'\n' && b != b'\r').collect();
    for chunk in bytes.chunks(4) {
        let mut val = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            val |= u32::from(table(c).ok_or(())?) << (18 - 6 * i);
        }
        if chunk.len() >= 2 { out.push((val >> 16) as u8); }
        if chunk.len() >= 3 { out.push((val >> 8) as u8); }
        if chunk.len() >= 4 { out.push(val as u8); }
    }
    Ok(out)
}

pub fn routes() -> Router {
    Router::new()
        .route("/v1/auth/me", get(get_me).patch(update_me))
        .route("/v1/auth/change-password", post(change_password))
        .route("/v1/auth/mfa/setup", post(mfa_setup))
        .route("/v1/auth/mfa/verify", post(mfa_verify))
        .route("/v1/auth/mfa/backup-codes", post(mfa_backup_codes))
        .route("/v1/auth/mfa/disable", post(mfa_disable))
        .route("/v1/auth/me/riwayat-sesi", get(get_riwayat_sesi))
}
