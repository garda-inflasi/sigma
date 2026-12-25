//! Unified profile & MFA management routes (8 `/v1/auth/me*`, `/change-password`, `/mfa/*`;
//! `/v1/auth/me/aktivitas` is registered in `auth.rs` = 9 total profile endpoints), all live!

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderMap, Method};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use identity::validate_password_policy;
use kernel::{Principal, validate_name};
use rand::{Rng, RngCore};
use security::jwt::DEFAULT_ACCESS_TTL_SECS;
use security::password::{hash_password, verify_password};
use security::qr::{build_otpauth_uri, encode_base32_nopad, render_qr_data_url, render_qr_svg};
use security::totp::{decode_stored_secret, encode_secret_b64, verify_totp};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::auth::backup_code_hash;
use crate::impersonation::pemanggil;
use crate::live::G1LiveDeps;
use crate::sesi;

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

const BACKUP_CODES: usize = 10;
/// Without characters that are easily confused (0/O, 1/I/L).
const BACKUP_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

/// New backup codes (`XXXXX-XXXXX`) and the hashes to store.
fn generate_backup_codes(uid: Uuid) -> (Vec<String>, Vec<String>) {
    let mut rng = rand::rng();
    let mut group = || -> String {
        (0..5).map(|_| BACKUP_ALPHABET[rng.random_range(0..BACKUP_ALPHABET.len())] as char).collect()
    };
    let codes: Vec<String> = (0..BACKUP_CODES).map(|_| format!("{}-{}", group(), group())).collect();
    let hashes = codes.iter().map(|c| backup_code_hash(&uid.to_string(), c)).collect();
    (codes, hashes)
}

async fn get_me(
    deps: Option<Extension<G1LiveDeps>>,
    principal: Option<Extension<Principal>>,
) -> Response {
    let Some(Extension(p)) = principal else {
        return ApiError::new(ProblemCode::Unauthorized, "tidak terautentikasi").into_response();
    };
    let Some((repo, auth)) = deps.and_then(|Extension(d)| Some((d.domain?, d.auth_ops))) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter postgres-primary untuk profil belum di-wire").into_response();
    };
    let running = match (auth, pemanggil(&p).filter(|c| c.impersonasi.is_some())) {
        (Some(auth), Some(caller)) => match auth.impersonation_of(caller).await {
            Ok(rec) => rec,
            Err(e) => return http_core::internal_error("profile", e),
        },
        _ => None,
    };
    match repo.get_me(&p.user_id).await {
        Ok(Some(mut data)) => {
            if let Some(rec) = running {
                data["impersonasi"] = rec.meta();
            }
            Json(json!({ "code": "OK", "data": data, "permissions": p.permissions })).into_response()
        }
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

fn check_name(raw: &str) -> Result<String, String> {
    match raw.trim().chars().count() {
        0..3 => Err("Nama minimal 3 karakter".into()),
        3..=100 => validate_name("nama", raw, 100).map_err(|e| e.to_string()),
        _ => Err("Nama maksimal 100 karakter".into()),
    }
}

/// Indonesian number in E.164 form; `None` for an empty text, which removes the number.
/// Same rule as `chk_pengguna_telepon` and the web form: 8 to 13 digits after 62, not starting with 0.
fn check_phone(raw: &str) -> Result<Option<String>, String> {
    let text: String = raw.chars().filter(|c| !c.is_whitespace() && !"-.()".contains(*c)).collect();
    if text.is_empty() {
        return Ok(None);
    }
    ["+62", "62", "0"]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .filter(|n| (8..=13).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit()))
        .map(|n| Some(format!("+62{n}")))
        .ok_or_else(|| "Nomor telepon tidak valid".into())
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
    let bad = |text: String| ApiError::new(ProblemCode::ValidationFailed, text).into_response();
    if body.nama.is_none() && body.telepon.is_none() {
        return bad("Tidak ada perubahan".into());
    }
    let nama = match body.nama.as_deref().map(check_name).transpose() {
        Ok(n) => n,
        Err(text) => return bad(text),
    };
    let telepon = match body.telepon.as_deref().map(check_phone).transpose() {
        Ok(t) => t,
        Err(text) => return bad(text),
    };
    let Some((ops, domain)) = deps.and_then(|Extension(d)| d.ops_17_21.zip(d.domain)) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter profil belum di-wire").into_response();
    };
    if let Err(e) = ops.update_profile_tx(uid, nama.as_deref(), telepon.as_ref().map(Option::as_deref)).await {
        return http_core::internal_error("profile", e);
    }
    match domain.get_me(&p.user_id).await {
        Ok(Some(data)) => Json(json!({ "code": "OK", "message": "Profil diperbarui", "data": data })).into_response(),
        Ok(None) => ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response(),
        Err(e) => http_core::internal_error("profile", e),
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
    client_ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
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
    let Some(ops) = live.ops_17_21.as_ref() else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter profil belum di-wire").into_response();
    };
    let Some((hash, _, _, _)) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    if !verify_password(&body.old_password, &hash) {
        return ApiError::new(ProblemCode::Unauthorized, "Password lama salah").into_response();
    }
    let new_hash = match hash_password(&body.new_password) {
        Ok(h) => h,
        Err(e) => return ApiError::new(ProblemCode::ValidationFailed, e.to_string()).into_response(),
    };
    if let Err(e) = ops.change_password_tx(uid, &new_hash).await {
        return http_core::internal_error("profile", e);
    }

    if let Some((access_token, refresh_token)) =
        sesi::renew_current_session(&live, &p, &sesi::asal(&client_ip, &headers)).await
    {
        return Json(json!({
            "code": "200",
            "message": "Kata sandi berhasil diperbarui",
            "data": {
                "access_token": access_token,
                "refresh_token": refresh_token,
                "token_type": "Bearer",
                "expires_in": DEFAULT_ACCESS_TTL_SECS
            }
        }))
        .into_response();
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
    client_ip: Option<Extension<ClientIp>>,
    headers: HeaderMap,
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
    let (Some(ops), Some(kr)) = (live.ops_17_21.as_ref(), live.keyring.as_ref()) else {
        return ApiError::new(ProblemCode::ServiceUnavailable, "adapter MFA/keyring belum di-wire").into_response();
    };
    let Some((_, _, _, Some(sealed))) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::ValidationFailed, "secret MFA belum disiapkan").into_response();
    };
    let plain = match kr.open(&sealed) {
        Ok(s) => s,
        Err(e) => return http_core::internal_error("profile", e),
    };
    let Some(secret_bytes) = decode_stored_secret(&plain) else {
        return ApiError::new(ProblemCode::InternalError, "format secret MFA tidak valid").into_response();
    };
    if verify_totp(&secret_bytes, &body.code, chrono::Utc::now().timestamp(), -1).is_none() {
        // Not 401: the web answers that with a session refresh and a second attempt.
        let text = "Kode verifikasi tidak valid. Periksa kode atau tunggu kode berikutnya.";
        return ApiError::new(ProblemCode::ValidationFailed, text).into_response();
    }
    let (raw_codes, hashed_codes) = generate_backup_codes(uid);
    if let Err(e) = ops.activate_mfa_with_codes_tx(uid, &hashed_codes).await {
        return http_core::internal_error("profile", e);
    }
    let mut data = json!({ "mfa_aktif": true, "kode_cadangan": raw_codes, "backup_codes": raw_codes });
    if let Some((access_token, refresh_token)) =
        sesi::renew_current_session(&live, &p, &sesi::asal(&client_ip, &headers)).await
    {
        data["access_token"] = access_token.into();
        data["refresh_token"] = refresh_token.into();
        data["token_type"] = "Bearer".into();
        data["expires_in"] = DEFAULT_ACCESS_TTL_SECS.into();
    }
    Json(json!({ "code": "OK", "data": data })).into_response()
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
    let Some((hash, mfa_aktif, _, _)) = ops.get_password_and_mfa_flags(uid).await.ok().flatten() else {
        return ApiError::new(ProblemCode::NotFound, "pengguna tidak ditemukan").into_response();
    };
    if !mfa_aktif {
        return ApiError::new(ProblemCode::ValidationFailed, "MFA belum aktif").into_response();
    }
    if !verify_password(&body.password, &hash) {
        return ApiError::new(ProblemCode::Unauthorized, "konfirmasi kata sandi salah").into_response();
    }
    let (raw_codes, hashed_codes) = generate_backup_codes(uid);
    if let Err(e) = ops.activate_mfa_with_codes_tx(uid, &hashed_codes).await {
        return http_core::internal_error("profile", e);
    }
    Json(json!({ "code": "OK", "data": { "kode_cadangan": raw_codes, "backup_codes": raw_codes } })).into_response()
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

pub fn routes() -> Router {
    Router::new()
        .route("/v1/auth/me", get(get_me).patch(update_me))
        .route("/v1/auth/change-password", post(change_password))
        .route("/v1/auth/mfa/setup", post(mfa_setup))
        .route("/v1/auth/mfa/verify", post(mfa_verify))
        .route("/v1/auth/mfa/backup-codes", post(mfa_backup_codes))
        .route("/v1/auth/mfa/disable", post(mfa_disable))
        .route("/v1/auth/me/riwayat-sesi", get(sesi::history))
}
