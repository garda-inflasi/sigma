//! Public sign-in routes and `/.well-known/jwks.json`. The rules are in the `identity` context; here requests become
//! commands and results become the answers the web expects.

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use http::{HeaderMap, HeaderValue, Method, header};
use http_core::{
    ApiError, AuthMode, ClientIp, LimitedJson, ProblemCode, RateScope, RoutePolicy, RouteTable, coded_error,
    sisa_detik,
};
use identity::application::ports::inbound::{
    AktivasiCommand, BuktiGoogle, HasilMasuk, KodeMfa, MasukCommand, MasukGoogleCommand, ResetSandiCommand,
    SesiTerbit, SetelahAktivasi, ValidasiMfaCommand,
};
use identity::application::{GalatGoogle, IdentitasError, IdentitasUseCases};
use identity::domain::akun::email_baku;
use identity::domain::sesi::Asal;
use kernel::{RepoError, SecretString};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::live::G1LiveDeps;
use crate::passkey;
use crate::sesi::{self, asal};

pub const AUTH_ROUTE_SPECS: &[(Method, &str, AuthMode, RateScope, &str)] = &[
    (Method::POST, "/v1/auth/login", AuthMode::Public, RateScope::AuthCredentialsIp, "Login email & kata sandi"),
    (Method::POST, "/v1/auth/refresh", AuthMode::Public, RateScope::GlobalIp, "Rotasi refresh token"),
    (Method::POST, "/v1/auth/forgot-password", AuthMode::Public, RateScope::AuthCredentialsIp, "Permintaan reset kata sandi"),
    (Method::POST, "/v1/auth/reset-password", AuthMode::Public, RateScope::AuthCredentialsIp, "Reset kata sandi dengan token"),
    (Method::POST, "/v1/auth/aktivasi", AuthMode::Public, RateScope::AuthCredentialsIp, "Aktivasi undangan akun"),
    (Method::POST, "/v1/auth/mfa/validate", AuthMode::MfaChallenge, RateScope::AuthCredentialsIp, "Validasi TOTP / kode cadangan"),
    (Method::GET, "/v1/auth/passkey/status", AuthMode::Public, RateScope::GlobalIp, "Status masuk dengan passkey"),
    (Method::POST, "/v1/auth/passkey/masuk/mulai", AuthMode::Public, RateScope::AuthCredentialsIp, "Mulai masuk dengan passkey"),
    (Method::POST, "/v1/auth/passkey/masuk/selesai", AuthMode::Public, RateScope::AuthCredentialsIp, "Masuk dengan jawaban passkey"),
    (Method::GET, "/v1/auth/passkey", AuthMode::Bearer, RateScope::UserOrIp, "Daftar passkey akun sendiri"),
    (Method::DELETE, "/v1/auth/passkey/{id}", AuthMode::Bearer, RateScope::UserOrIp, "Hapus satu passkey milik sendiri"),
    (Method::POST, "/v1/auth/passkey/daftar/mulai", AuthMode::Bearer, RateScope::UserOrIp, "Mulai mendaftarkan perangkat (konfirmasi sandi)"),
    (Method::POST, "/v1/auth/passkey/daftar/selesai", AuthMode::Bearer, RateScope::UserOrIp, "Simpan passkey perangkat"),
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

fn insert_policies(
    table: &mut RouteTable,
    specs: &[(Method, &str, AuthMode, RateScope, &str)],
) -> Result<(), String> {
    for (method, path, auth_mode, rate_scope, _) in specs {
        let mut policy = RoutePolicy::default_public(*path);
        policy.auth_mode = *auth_mode;
        policy.rate_scope = *rate_scope;
        table.insert(method.clone(), policy)?;
    }
    Ok(())
}

pub fn register_policies(table: &mut RouteTable) -> Result<(), String> {
    insert_policies(table, AUTH_ROUTE_SPECS)?;
    let mut jwks = RoutePolicy::default_public("/.well-known/jwks.json");
    jwks.allow_public_cache = true;
    table.insert(Method::GET, jwks)?;
    Ok(())
}

/// Random token of 256 bits.
pub fn new_opaque_token() -> String {
    let mut buf = [0u8; 32];
    rand::rng().fill_bytes(&mut buf);
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

type Deps = Option<Extension<G1LiveDeps>>;
type Ip = Option<Extension<ClientIp>>;

fn belum_dipasang() -> Response {
    ApiError::new(ProblemCode::ServiceUnavailable, "adapter auth belum di-wire").into_response()
}

/// Use cases and the origin of the request, as a session of the application served.
pub(crate) fn identitas(deps: &Deps, ip: &Ip, headers: &HeaderMap) -> Result<(IdentitasUseCases, Asal), Box<Response>> {
    let live = deps.as_ref().map(|Extension(d)| d);
    live.and_then(|d| Some((d.identitas.clone()?, asal(ip, headers).dari(d.klien))))
        .ok_or_else(|| Box::new(belum_dipasang()))
}

pub(crate) fn galat(e: IdentitasError) -> Response {
    use IdentitasError as E;
    let kode = match &e {
        E::Validasi(_)
        | E::SandiLemah(_)
        | E::SandiSama
        | E::ProfilTidakValid(_)
        | E::MfaBelumAktif
        | E::SesiSedangDipakai
        | E::MfaBelumDisiapkan
        // Not 401: the web answers that with a session refresh and a second attempt.
        | E::PasskeyGagalDaftar
        | E::KodeAktivasiSalah => ProblemCode::ValidationFailed,
        E::AkunTidakAda | E::SesiTidakAda | E::PasskeyTidakAda => ProblemCode::NotFound,
        E::KonfirmasiSalah => ProblemCode::Unauthorized,
        E::MfaSudahAktif | E::SesiTanpaId | E::PasskeyNonaktif | E::PasskeyPenuh => ProblemCode::Conflict,
        E::MfaDiwajibkan => ProblemCode::Forbidden,
        E::KredensialSalah => ProblemCode::InvalidCredentials,
        E::AkunTerkunci { sampai } => {
            // The same for an address without an account.
            let sisa = sisa_detik(*sampai);
            let data = json!({ "terkunci_sampai": sampai, "sisa_detik": sisa });
            let kode = ProblemCode::AccountLocked;
            let mut resp = coded_error(kode, kode.as_str(), &e.to_string(), Some(data));
            resp.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(sisa));
            return resp;
        }
        E::TerlaluSering { sampai } => return ApiError::rate_limited(sisa_detik(*sampai)).into_response(),
        E::TantanganBerakhir => ProblemCode::MfaChallengeExpired,
        E::KodeMfaSalah => ProblemCode::MfaCodeInvalid,
        E::SesiBerakhir(_) | E::TautanTidakBerlaku(_) | E::StateGoogleTidakValid | E::PasskeyDitolak => {
            ProblemCode::Unauthorized
        },
        E::Google(GalatGoogle::Ditolak(_)) => ProblemCode::Unauthorized,
        E::GoogleTidakTerdaftar => ProblemCode::Forbidden,
        E::Google(GalatGoogle::Nonaktif) => ProblemCode::Conflict,
        E::Repo(RepoError::Unavailable(_)) | E::Google(GalatGoogle::Repo(_)) => {
            tracing::error!(error = %e, "layanan masuk tidak tersedia");
            let teks = "Layanan sedang tidak tersedia. Coba lagi nanti.";
            return ApiError::new(ProblemCode::ServiceUnavailable, teks).into_response();
        }
        E::Repo(RepoError::Internal(_)) => return http_core::internal_error("auth", e),
    };
    ApiError::new(kode, e.to_string()).into_response()
}

pub(crate) fn pesan(teks: &str) -> Response {
    Json(json!({ "code": "OK", "message": teks })).into_response()
}

pub(crate) fn jawab_sesi(s: SesiTerbit, teks: &str) -> Response {
    Json(json!({
        "code": "OK",
        "message": teks,
        "data": {
            "access_token": s.akses.expose(),
            "refresh_token": s.refresh.expose(),
            "token_type": "Bearer",
            "expires_in": s.berlaku_detik,
            "mfa_setup_diwajibkan": s.akun.wajib_setup_mfa(),
            "user": {
                "id": s.akun.id,
                "nama": s.akun.nama,
                "email": s.akun.email,
                "role": s.akun.peran,
                "permissions": s.izin,
                "wajib_ganti_password": s.akun.wajib_ganti_password,
            }
        }
    }))
    .into_response()
}

fn jawab_masuk(hasil: Result<HasilMasuk, IdentitasError>, teks: &str) -> Response {
    match hasil {
        Ok(HasilMasuk::Sesi(s)) => jawab_sesi(*s, teks),
        Ok(HasilMasuk::PerluMfa { tantangan, berlaku_detik }) => Json(json!({
            "code": "OK",
            "message": "Verifikasi MFA diperlukan",
            "data": { "mfa_required": true, "mfa_token": tantangan.expose(), "expires_in": berlaku_detik }
        }))
        .into_response(),
        Err(e) => galat(e),
    }
}

#[derive(Deserialize)]
struct LoginReq {
    email: String,
    password: String,
}

async fn login_handler(deps: Deps, ip: Ip, headers: HeaderMap, LimitedJson(b): LimitedJson<LoginReq>) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let cmd = MasukCommand { email: b.email, sandi: SecretString::new(b.password), asal };
    jawab_masuk(uc.masuk.jalankan(cmd).await, "Login berhasil")
}

async fn jwks_handler() -> Json<Value> {
    Json(json!({ "keys": [] }))
}

async fn sso_status_handler(deps: Deps) -> Json<Value> {
    let uc = deps.and_then(|Extension(d)| d.identitas);
    Json(json!({
        "enabled": uc.is_some_and(|u| u.masuk_google.is_aktif()),
        "provider": "google"
    }))
}

#[derive(Deserialize)]
struct ForgotPasswordReq {
    email: String,
}

async fn forgot_password_handler(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<ForgotPasswordReq>,
) -> Response {
    let (uc, _) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    if !email_baku(&b.email).contains('@') {
        return ApiError::new(ProblemCode::ValidationFailed, "format email tidak valid").into_response();
    }
    // Answered first: the time an e-mail takes would tell which addresses have an account.
    tokio::spawn(async move { uc.minta_reset.jalankan(&b.email).await });
    pesan("Jika alamat email terdaftar, tautan reset kata sandi telah dikirim.")
}

#[derive(Deserialize)]
struct ResetPasswordReq {
    token: String,
    #[serde(alias = "password")]
    new_password: String,
}

async fn reset_password_handler(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<ResetPasswordReq>,
) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let cmd = ResetSandiCommand {
        token: SecretString::new(b.token),
        sandi: SecretString::new(b.new_password),
        asal,
    };
    match uc.reset_sandi.jalankan(cmd).await {
        Ok(()) => pesan("Kata sandi berhasil direset. Silakan masuk kembali."),
        Err(e) => galat(e),
    }
}

#[derive(Deserialize)]
struct AktivasiReq {
    token: String,
    password: String,
}

async fn aktivasi_handler(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<AktivasiReq>,
) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let cmd = AktivasiCommand {
        kode_undangan: SecretString::new(b.token),
        sandi: SecretString::new(b.password),
        asal,
    };
    match uc.aktivasi.jalankan(cmd, SetelahAktivasi::Berhenti).await {
        Ok(_) => pesan("Akun berhasil diaktifkan. Silakan login."),
        Err(e) => galat(e),
    }
}

#[derive(Deserialize)]
struct MfaValidateReq {
    mfa_token: Option<String>,
    code: String,
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let nilai = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = nilai.strip_prefix("Bearer ").or_else(|| nilai.strip_prefix("bearer "))?.trim();
    Some(token.to_owned()).filter(|t| !t.is_empty())
}

async fn mfa_validate_handler(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<MfaValidateReq>,
) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let Some(tantangan) = bearer(&headers).or(b.mfa_token) else {
        return ApiError::new(ProblemCode::Unauthorized, "token tantangan MFA tidak ditemukan").into_response();
    };
    let cmd = ValidasiMfaCommand {
        tantangan: SecretString::new(tantangan),
        kode: KodeMfa::Apa(SecretString::new(b.code)),
        asal,
    };
    match uc.validasi_mfa.jalankan(cmd).await {
        Ok(s) => jawab_sesi(s, "Verifikasi MFA berhasil"),
        Err(e) => galat(e),
    }
}

async fn sso_google_authorize_handler(deps: Deps, ip: Ip, headers: HeaderMap) -> Response {
    let (uc, _) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    match uc.masuk_google.mulai().await {
        Ok(a) => Json(json!({ "code": "OK", "data": { "authorize_url": a.url, "state": a.state } })).into_response(),
        Err(e) => galat(e),
    }
}

#[derive(Deserialize)]
struct SsoCallbackReq {
    code: String,
    state: String,
}

async fn sso_google_callback_handler(
    deps: Deps,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<SsoCallbackReq>,
) -> Response {
    let (uc, asal) = match identitas(&deps, &ip, &headers) {
        Ok(v) => v,
        Err(r) => return *r,
    };
    let cmd = MasukGoogleCommand { state: b.state, bukti: BuktiGoogle::Kode(SecretString::new(b.code)), asal };
    jawab_masuk(uc.masuk_google.jalankan(cmd).await, "Login SSO berhasil")
}

pub fn routes() -> Router {
    Router::new()
        .route("/.well-known/jwks.json", get(jwks_handler))
        .route("/v1/auth/login", post(login_handler))
        .route("/v1/auth/refresh", post(sesi::refresh))
        .route("/v1/auth/forgot-password", post(forgot_password_handler))
        .route("/v1/auth/reset-password", post(reset_password_handler))
        .route("/v1/auth/aktivasi", post(aktivasi_handler))
        .route("/v1/auth/mfa/validate", post(mfa_validate_handler))
        .merge(passkey::routes())
        .route("/v1/auth/sso/status", get(sso_status_handler))
        .route("/v1/auth/sso/google/authorize", post(sso_google_authorize_handler))
        .route("/v1/auth/sso/google/callback", post(sso_google_callback_handler))
        .route("/v1/auth/logout", post(sesi::logout))
        .route("/v1/auth/logout-all", post(sesi::logout_all))
        .route("/v1/auth/sessions", get(sesi::list))
        .route("/v1/auth/sessions/{id}", delete(sesi::revoke_one))
        .route("/v1/auth/sessions/revoke-others", post(sesi::revoke_others))
        .route("/v1/auth/me/aktivitas", get(sesi::activity))
}
