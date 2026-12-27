//! Unified profile & MFA management routes (8 `/v1/auth/me*`, `/change-password`, `/mfa/*`;
//! `/v1/auth/me/aktivitas` is registered in `auth.rs` = 9 total profile endpoints), all live!

use axum::extract::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use http::{HeaderMap, Method};
use http_core::{ApiError, ClientIp, LimitedJson, ProblemCode, RoutePolicy, RouteTable};
use identity::application::IdentitasError;
use identity::application::ports::inbound::{
    AktifkanMfaCommand, GantiSandiCommand, KonfirmasiSandiCommand, SesiTerbit, UbahProfilCommand,
};
use identity::domain::profil::Profil;
use kernel::{Principal, SecretString};
use security::qr::{render_qr_data_url, render_qr_svg};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{galat, identitas};
use crate::impersonation::pemanggil;
use crate::live::G1LiveDeps;
use crate::sesi::{self, compact, sesi_pemanggil};

type Deps = Option<Extension<G1LiveDeps>>;
type Caller = Option<Extension<Principal>>;
type Ip = Option<Extension<ClientIp>>;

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

fn profil_json(p: &Profil) -> Value {
    let a = &p.akun;
    compact(json!({
        "id": a.id, "nama": a.nama, "email": a.email, "peran": a.peran, "role": a.peran, "lapis": p.lapis,
        "lembaga": a.lembaga.as_deref().unwrap_or_default(), "kabupaten_kode": a.kabupaten_kode, "telepon": p.telepon,
        "status": p.status, "terakhir_masuk": p.terakhir_masuk, "dibuat_pada": p.dibuat,
        "wajib_ganti_password": a.wajib_ganti_password, "mfa_aktif": a.mfa_aktif, "mfa_wajib": a.mfa_wajib,
        "mfa_setup_diwajibkan": a.wajib_setup_mfa(), "kode_cadangan_tersisa": p.kode_cadangan_tersisa,
    }))
}

fn jawab(hasil: Result<Response, Box<Response>>) -> Response {
    hasil.unwrap_or_else(|r| *r)
}

fn tolak(e: IdentitasError) -> Box<Response> {
    Box::new(galat(e))
}

fn token_json(s: &SesiTerbit) -> Value {
    json!({
        "access_token": s.akses.expose(),
        "refresh_token": s.refresh.expose(),
        "token_type": "Bearer",
        "expires_in": s.berlaku_detik,
    })
}

fn polos(rahasia: &[SecretString]) -> Vec<&str> {
    rahasia.iter().map(SecretString::expose).collect()
}

async fn get_me(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let baca = async {
        let caller = sesi_pemanggil(&principal)?;
        let (uc, _) = identitas(&deps, &ip, &headers)?;
        let hasil = uc.profil_saya.jalankan(caller.pengguna_id).await.map_err(tolak)?;
        let mut data = profil_json(&hasil.profil);
        let p = principal.as_ref().map(|Extension(p)| p);
        let auth = deps.as_ref().and_then(|Extension(d)| d.auth_ops.as_ref());
        if let (Some(auth), Some(c)) = (auth, p.and_then(pemanggil).filter(|c| c.impersonasi.is_some())) {
            let berjalan = auth.impersonation_of(c).await;
            if let Some(rec) = berjalan.map_err(|e| Box::new(http_core::internal_error("profile", e)))? {
                data["impersonasi"] = rec.meta();
            }
        }
        let izin = p.map(|p| &p.permissions);
        Ok(Json(json!({ "code": "OK", "data": data, "permissions": izin })).into_response())
    };
    jawab(baca.await)
}

#[derive(Debug, Deserialize)]
struct UpdateMeReq {
    nama: Option<String>,
    telepon: Option<String>,
}

async fn update_me(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<UpdateMeReq>,
) -> Response {
    let ubah = async {
        let pengguna_id = sesi_pemanggil(&principal)?.pengguna_id;
        if body.nama.is_none() && body.telepon.is_none() {
            let kosong = ApiError::new(ProblemCode::ValidationFailed, "Tidak ada perubahan");
            return Err(Box::new(kosong.into_response()));
        }
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = UbahProfilCommand { pengguna_id, nama: body.nama, telepon: body.telepon, asal };
        uc.ubah_profil.jalankan(cmd).await.map_err(tolak)?;
        let data = profil_json(&uc.profil_saya.jalankan(pengguna_id).await.map_err(tolak)?.profil);
        Ok(Json(json!({ "code": "OK", "message": "Profil diperbarui", "data": data })).into_response())
    };
    jawab(ubah.await)
}

#[derive(Deserialize)]
struct ChangePasswordReq {
    old_password: String,
    new_password: String,
}

async fn change_password(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<ChangePasswordReq>,
) -> Response {
    let ganti = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let (lama, baru) = (SecretString::new(body.old_password), SecretString::new(body.new_password));
        let hasil = uc.ganti_sandi.jalankan(GantiSandiCommand { pemanggil, lama, baru, asal }).await;
        let sesi = hasil.map_err(|e| match e {
            IdentitasError::KonfirmasiSalah => {
                Box::new(ApiError::new(ProblemCode::Unauthorized, "Password lama salah").into_response())
            }
            e => tolak(e),
        })?;
        let pesan = "Kata sandi berhasil diperbarui";
        Ok(Json(json!({ "code": "200", "message": pesan, "data": token_json(&sesi) })).into_response())
    };
    jawab(ganti.await)
}

async fn mfa_setup(deps: Deps, principal: Caller, ip: Ip, headers: HeaderMap) -> Response {
    let siapkan = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let r = uc.siapkan_mfa.jalankan(pemanggil.pengguna_id, asal).await.map_err(tolak)?;
        let uri = r.uri.expose();
        let gagal = |e| Box::new(http_core::internal_error("profile", e));
        Ok(Json(json!({
            "code": "OK",
            "data": {
                "secret": r.base32.expose(),
                "provisioning_uri": uri,
                "otpauth_uri": uri,
                "qr_svg": render_qr_svg(uri).map_err(gagal)?,
                "qr_data_url": render_qr_data_url(uri).map_err(gagal)?,
                "configured": true
            }
        }))
        .into_response())
    };
    jawab(siapkan.await)
}

#[derive(Deserialize)]
struct MfaVerifyReq {
    code: String,
}

async fn mfa_verify(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<MfaVerifyReq>,
) -> Response {
    let aktifkan = async {
        let pemanggil = sesi_pemanggil(&principal)?;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = AktifkanMfaCommand { pemanggil, kode: SecretString::new(body.code), asal };
        let hasil = uc.aktifkan_mfa.jalankan(cmd).await.map_err(tolak)?;
        let mut data = token_json(&hasil.sesi);
        data["mfa_aktif"] = true.into();
        data["kode_cadangan"] = polos(&hasil.kode_cadangan).into();
        data["backup_codes"] = data["kode_cadangan"].clone();
        Ok(Json(json!({ "code": "OK", "data": data })).into_response())
    };
    jawab(aktifkan.await)
}

#[derive(Deserialize)]
struct PasswordConfirmReq {
    password: String,
}

async fn mfa_backup_codes(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<PasswordConfirmReq>,
) -> Response {
    let buat = async {
        let pengguna_id = sesi_pemanggil(&principal)?.pengguna_id;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = KonfirmasiSandiCommand { pengguna_id, sandi: SecretString::new(body.password), asal };
        let kode = uc.kode_cadangan_baru.jalankan(cmd).await.map_err(tolak)?;
        let kode = polos(&kode);
        Ok(Json(json!({ "code": "OK", "data": { "kode_cadangan": kode, "backup_codes": kode } })).into_response())
    };
    jawab(buat.await)
}

async fn mfa_disable(
    deps: Deps,
    principal: Caller,
    ip: Ip,
    headers: HeaderMap,
    LimitedJson(body): LimitedJson<PasswordConfirmReq>,
) -> Response {
    let matikan = async {
        let pengguna_id = sesi_pemanggil(&principal)?.pengguna_id;
        let (uc, asal) = identitas(&deps, &ip, &headers)?;
        let cmd = KonfirmasiSandiCommand { pengguna_id, sandi: SecretString::new(body.password), asal };
        uc.nonaktifkan_mfa.jalankan(cmd).await.map_err(tolak)?;
        Ok(Json(json!({ "code": "OK", "message": "MFA dinonaktifkan" })).into_response())
    };
    jawab(matikan.await)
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
