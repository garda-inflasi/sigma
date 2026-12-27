//! Sign-in and the life of a session. Every way to sign in answers with the same [`SesiDto`].

mod dto;
pub(crate) mod errors;

use axum::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, AuthMode, ClientIp, LimitedJson, RateScope, RoutePolicy};
use identity::application::IdentitasUseCases;
use identity::application::ports::inbound::{
    AktivasiCommand, BuktiGoogle, BuktiKeluar, HasilMasuk, KodeMfa, MasukCommand, MasukGoogleCommand,
    PerbaruiSesiCommand, ResetSandiCommand, SetelahAktivasi, ValidasiMfaCommand,
};
use identity::domain::sesi::{Asal, Klien, Perangkat};
use kernel::SecretString;
use serde::Serialize;
use utoipa::ToSchema;

pub(crate) use dto::debug_tertutup;
pub use dto::{
    AktivasiReq, AwalGoogleDto, GoogleReq, KeluarReq, LupaSandiReq, MasukReq, MfaReq, RefreshReq,
    ResetSandiReq, SesiDto, SsoDto, TokenDto,
};
use errors::galat;

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab};
use crate::galat::Galat;
use crate::harga::wajib;
use crate::klien::KlienApp;
use crate::rute::{Daftar, Siap};

type Uc = Extension<Siap<IdentitasUseCases>>;
pub(crate) type Ip = Option<Extension<ClientIp>>;
pub(crate) type Klient = Option<Extension<KlienApp>>;

const MFA_PATH: &str = "/v1/auth/mfa/validate";
pub const LOGOUT_PATH: &str = "/v1/auth/logout";

fn publik(path: &str, laju: RateScope) -> RoutePolicy {
    RoutePolicy {
        rate_scope: laju,
        ..RoutePolicy::default_public(path)
    }
}

pub(crate) fn rute(uc: Option<IdentitasUseCases>) -> Daftar {
    use RateScope::{AuthCredentialsIp, AuthSsoIp, GlobalIp};
    let mut r = Daftar::default();
    for (path, laju, handler) in [
        ("/v1/auth/login", AuthCredentialsIp, post(login)),
        (MFA_PATH, AuthCredentialsIp, post(validasi_mfa)),
        ("/v1/auth/aktivasi", AuthCredentialsIp, post(aktivasi)),
        ("/v1/auth/forgot-password", AuthCredentialsIp, post(lupa_sandi)),
        ("/v1/auth/reset-password", AuthCredentialsIp, post(reset_sandi)),
        ("/v1/auth/sso/google/mobile/mulai", AuthSsoIp, post(google_mulai)),
        ("/v1/auth/sso/google/mobile", AuthSsoIp, post(google)),
        // Many phones share the address of their operator, so these only have the general limit.
        ("/v1/auth/refresh", GlobalIp, post(refresh)),
        (LOGOUT_PATH, GlobalIp, post(logout)),
    ] {
        let mut kebijakan = publik(path, laju);
        if path == MFA_PATH {
            kebijakan.auth_mode = AuthMode::MfaChallenge;
        }
        r = r.rute(Method::POST, kebijakan, handler);
    }
    let mut r = r
        .rute(
            Method::GET,
            publik("/v1/auth/sso/status", GlobalIp),
            get(sso_status),
        )
        .rute(
            Method::POST,
            RoutePolicy::bearer("/v1/auth/logout-all"),
            post(logout_all),
        );
    r.router = r.router.layer(Extension(Siap::baru(uc)));
    r
}

/// Where a request came from, with the phone as its headers describe it.
pub(crate) fn asal(ip: &Ip, headers: &HeaderMap, klien: &Klient, nama: Option<&str>) -> Asal {
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok());
    let perangkat = klien.as_ref().map(|Extension(k)| Perangkat {
        id: k.perangkat,
        nama: None,
        platform: Some(k.platform.nama().into()),
        versi_app: Some(k.versi.to_string()),
    });
    Asal {
        klien: Klien::Mobile,
        perangkat: perangkat.unwrap_or_default().bernama(nama),
        ..Asal::new(ip.as_ref().map(|Extension(c)| c.0.as_str()), ua)
    }
}

/// An answer that no cache may keep.
pub(crate) fn rahasia<T: Serialize + ToSchema>(id: &str, isi: T) -> Response {
    let mut resp = jawab(id, isi);
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    resp
}

/// Masuk dengan email dan kata sandi
///
/// Email tidak terdaftar, kata sandi salah, dan akun nonaktif dijawab sama. Setelah 5 kali gagal akun terkunci 15 menit,
/// juga untuk kata sandi yang benar.
///
/// `mfa_required: true` berarti belum masuk: kirim `mfa_token` bersama kode ke `mfa/validate`.
#[utoipa::path(post, path = "/v1/auth/login", tag = "Masuk", request_body = MasukReq,
    responses(
        (status = 200, body = Data<SesiDto>),
        (status = 401, description = "`KREDENSIAL_SALAH`", body = Galat),
        (status = 423, description = "`AKUN_TERKUNCI`; lihat `Retry-After`", body = Galat)))]
pub async fn login(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<MasukReq>,
) -> Result<Response, ApiError> {
    let cmd = MasukCommand {
        email: b.email,
        sandi: SecretString::new(b.password),
        asal: asal(&ip, &headers, &klien, b.device.as_deref()),
    };
    let hasil = uc.ambil()?.masuk.jalankan(cmd).await.map_err(galat)?;
    Ok(rahasia(&id, SesiDto::from(hasil)))
}

/// Kode dan kode cadangan: tepat satu.
fn kode_mfa(b: &MfaReq) -> Result<KodeMfa, ApiError> {
    let isi = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(SecretString::new)
    };
    match (isi(&b.code), isi(&b.backup_code)) {
        (Some(k), None) => Ok(KodeMfa::Totp(k)),
        (None, Some(k)) => Ok(KodeMfa::Cadangan(k)),
        _ => Err(wajib("code", "kirim tepat satu dari code atau backup_code")),
    }
}

/// Selesaikan verifikasi 2 langkah
///
/// Setelah 5 kode salah dijawab 429 selama 15 menit. 401 `MFA_KEDALUWARSA`: ulangi dari login.
#[utoipa::path(post, path = "/v1/auth/mfa/validate", tag = "Masuk", request_body = MfaReq,
    responses(
        (status = 200, body = Data<SesiDto>),
        (status = 401, description = "`MFA_KODE_SALAH` atau `MFA_KEDALUWARSA`", body = Galat)))]
pub async fn validasi_mfa(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<MfaReq>,
) -> Result<Response, ApiError> {
    let cmd = ValidasiMfaCommand {
        kode: kode_mfa(&b)?,
        tantangan: SecretString::new(b.mfa_token),
        asal: asal(&ip, &headers, &klien, b.device.as_deref()),
    };
    let sesi = uc.ambil()?.validasi_mfa.jalankan(cmd).await.map_err(galat)?;
    Ok(rahasia(&id, SesiDto::from(sesi)))
}

/// Cek apakah masuk dengan Google aktif
#[utoipa::path(get, path = "/v1/auth/sso/status", tag = "Masuk",
    responses((status = 200, body = Data<SsoDto>)))]
pub async fn sso_status(IdPermintaan(id): IdPermintaan, Extension(uc): Uc) -> Response {
    let google = uc.ambil().is_ok_and(|u| u.masuk_google.is_aktif());
    jawab(&id, SsoDto { google })
}

/// Mulai masuk dengan Google
#[utoipa::path(post, path = "/v1/auth/sso/google/mobile/mulai", tag = "Masuk",
    responses(
        (status = 200, body = Data<AwalGoogleDto>),
        (status = 409, description = "`SSO_NONAKTIF`", body = Galat)))]
pub async fn google_mulai(IdPermintaan(id): IdPermintaan, Extension(uc): Uc) -> Result<Response, ApiError> {
    let awal = uc.ambil()?.masuk_google.mulai().await.map_err(galat)?;
    Ok(rahasia(&id, AwalGoogleDto::from(awal)))
}

/// Masuk dengan ID token Google
///
/// Hanya untuk akun yang sudah terdaftar; akun baru tidak dibuatkan. 2FA tetap berlaku.
#[utoipa::path(post, path = "/v1/auth/sso/google/mobile", tag = "Masuk", request_body = GoogleReq,
    responses(
        (status = 200, body = Data<SesiDto>),
        (status = 401, description = "`GOOGLE_DITOLAK`: `id_token` atau `state` tidak berlaku; mulai lagi", body = Galat),
        (status = 403, description = "`AKUN_TIDAK_TERDAFTAR`", body = Galat),
        (status = 409, description = "`SSO_NONAKTIF`", body = Galat)))]
pub async fn google(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<GoogleReq>,
) -> Result<Response, ApiError> {
    let cmd = MasukGoogleCommand {
        state: b.state,
        bukti: BuktiGoogle::IdToken(SecretString::new(b.id_token)),
        asal: asal(&ip, &headers, &klien, b.device.as_deref()),
    };
    let hasil = uc.ambil()?.masuk_google.jalankan(cmd).await.map_err(galat)?;
    Ok(rahasia(&id, SesiDto::from(hasil)))
}

/// Aktifkan akun undangan dan langsung masuk
#[utoipa::path(post, path = "/v1/auth/aktivasi", tag = "Masuk", request_body = AktivasiReq,
    responses(
        (status = 200, body = Data<SesiDto>),
        (status = 422, description = "`TAUTAN_TIDAK_BERLAKU` atau `PASSWORD_LEMAH`", body = Galat)))]
pub async fn aktivasi(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<AktivasiReq>,
) -> Result<Response, ApiError> {
    let cmd = AktivasiCommand {
        kode_undangan: SecretString::new(b.kode_undangan),
        sandi: SecretString::new(b.password),
        asal: asal(&ip, &headers, &klien, b.device.as_deref()),
    };
    let hasil: Option<HasilMasuk> = uc
        .ambil()?
        .aktivasi
        .jalankan(cmd, SetelahAktivasi::Masuk)
        .await
        .map_err(galat)?;
    Ok(match hasil {
        Some(hasil) => rahasia(&id, SesiDto::from(hasil)),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// Minta tautan atur ulang kata sandi
///
/// Selalu 202, terdaftar atau tidak.
#[utoipa::path(post, path = "/v1/auth/forgot-password", tag = "Masuk", request_body = LupaSandiReq,
    responses((status = 202, description = "Diterima; tanpa body")))]
pub async fn lupa_sandi(
    Extension(uc): Uc,
    LimitedJson(b): LimitedJson<LupaSandiReq>,
) -> Result<StatusCode, ApiError> {
    let minta = uc.ambil()?.minta_reset.clone();
    // Answered first: the time an e-mail takes would tell which addresses have an account.
    tokio::spawn(async move { minta.jalankan(&b.email).await });
    Ok(StatusCode::ACCEPTED)
}

/// Atur ulang kata sandi dengan tautan email
///
/// Semua sesi akun ini berakhir, di web dan di HP.
#[utoipa::path(post, path = "/v1/auth/reset-password", tag = "Masuk", request_body = ResetSandiReq,
    responses(
        (status = 204, description = "Berhasil; masuk lagi dengan kata sandi baru"),
        (status = 422, description = "`TAUTAN_TIDAK_BERLAKU` atau `PASSWORD_LEMAH`", body = Galat)))]
pub async fn reset_sandi(
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<ResetSandiReq>,
) -> Result<StatusCode, ApiError> {
    let cmd = ResetSandiCommand {
        token: SecretString::new(b.token),
        sandi: SecretString::new(b.password),
        asal: asal(&ip, &headers, &klien, None),
    };
    uc.ambil()?.reset_sandi.jalankan(cmd).await.map_err(galat)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Tukar refresh token
///
/// Aman diulang selama balasannya belum diterima: token yang sama menghasilkan pengganti yang sama. Setelah penggantinya
/// dipakai, token lama yang muncul lagi dianggap dicuri dan seluruh sesi berakhir. 401 berarti harus masuk lagi; antrean
/// luring tidak boleh dihapus.
#[utoipa::path(post, path = "/v1/auth/refresh", tag = "Masuk", request_body = RefreshReq,
    responses(
        (status = 200, body = Data<TokenDto>),
        (status = 401, description = "`TOKEN_TIDAK_VALID`", body = Galat)))]
pub async fn refresh(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<RefreshReq>,
) -> Result<Response, ApiError> {
    let cmd = PerbaruiSesiCommand {
        refresh: SecretString::new(b.refresh_token),
        asal: asal(&ip, &headers, &klien, None),
    };
    let sesi = uc.ambil()?.perbarui_sesi.jalankan(cmd).await.map_err(galat)?;
    Ok(rahasia(&id, TokenDto::from(sesi)))
}

/// Keluar dari HP ini
///
/// Sesi dikenali dari access token di `Authorization`, atau dari `refresh_token` bila itu sudah kedaluwarsa. Token yang
/// tidak dikenal tetap dijawab 204. Token push sesi ini ikut dihapus.
#[utoipa::path(post, path = "/v1/auth/logout", tag = "Masuk", request_body = KeluarReq,
    params(("Authorization" = Option<String>, Header, description = "`Bearer <access_token>`, boleh sudah kedaluwarsa")),
    responses((status = 204, description = "Sudah keluar")))]
pub async fn logout(
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<KeluarReq>,
) -> Result<StatusCode, ApiError> {
    let akses = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
        .map(SecretString::new);
    let bukti = BuktiKeluar::Token {
        akses,
        refresh: b.refresh_token.map(SecretString::new),
    };
    let asal = asal(&ip, &headers, &klien, None);
    uc.ambil()?.keluar.jalankan(bukti, asal).await.map_err(galat)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Keluar dari semua perangkat
///
/// Termasuk HP ini dan web.
#[utoipa::path(post, path = "/v1/auth/logout-all", tag = "Masuk",
    responses((status = 204, description = "Semua sesi berakhir")))]
pub async fn logout_all(
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let asal = asal(&ip, &headers, &klien, None);
    uc.ambil()?
        .keluar_semua
        .jalankan(pemanggil.id, asal)
        .await
        .map_err(galat)?;
    Ok(StatusCode::NO_CONTENT)
}
