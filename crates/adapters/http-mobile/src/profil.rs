//! The signed-in account: profile, password and the second sign-in step.

mod dto;

use axum::Extension;
use axum::response::Response;
use axum::routing::{MethodRouter, get, post};
use http::{HeaderMap, Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy};
use identity::application::ports::inbound::{
    AktifkanMfaCommand, GantiSandiCommand, KonfirmasiSandiCommand, UbahProfilCommand,
};
use identity::application::{IdentitasError, IdentitasUseCases};
use kernel::SecretString;
use security::qr::render_qr_svg;

pub use dto::{
    GantiSandiReq, KabupatenDto, KodeCadanganDto, KodeMfaReq, MfaAktifDto, PeranDto, ProfilDto,
    RahasiaMfaDto, SandiReq, UbahProfilReq,
};

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab};
use crate::galat::Galat;
use crate::harga::wajib;
use crate::masuk::errors::galat;
use crate::masuk::{Ip, Klient, SesiDto, asal, rahasia};
use crate::rute::{Daftar, Siap};

type Uc = Extension<Siap<IdentitasUseCases>>;

pub(crate) fn rute(uc: Option<IdentitasUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    let semua: [(&str, &[Method], MethodRouter); 6] = [
        (
            "/v1/auth/me",
            &[Method::GET, Method::PATCH],
            get(saya).patch(ubah),
        ),
        ("/v1/auth/change-password", &[Method::POST], post(ganti_sandi)),
        ("/v1/auth/mfa/setup", &[Method::POST], post(siapkan_mfa)),
        ("/v1/auth/mfa/verify", &[Method::POST], post(aktifkan_mfa)),
        ("/v1/auth/mfa/backup-codes", &[Method::POST], post(kode_cadangan)),
        ("/v1/auth/mfa/disable", &[Method::POST], post(nonaktifkan_mfa)),
    ];
    let mut r = Daftar::default();
    for (path, metode, handler) in semua {
        r.router = r.router.route(path, handler.layer(Extension(uc.clone())));
        let kebijakan = metode.iter().map(|m| (m.clone(), RoutePolicy::bearer(path)));
        r.kebijakan.extend(kebijakan);
    }
    r
}

/// Profil dan izin akun ini
#[utoipa::path(get, path = "/v1/auth/me", tag = "Profil",
    responses((status = 200, body = Data<ProfilDto>)))]
pub async fn saya(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
) -> Result<Response, ApiError> {
    let profil = uc.ambil()?.profil_saya.jalankan(pemanggil.id).await;
    Ok(jawab(&id, ProfilDto::from(profil.map_err(galat)?)))
}

/// Ubah nama atau nomor telepon
#[utoipa::path(patch, path = "/v1/auth/me", tag = "Profil", request_body = UbahProfilReq,
    responses(
        (status = 200, description = "Profil terbaru", body = Data<ProfilDto>),
        (status = 422, description = "`NAMA_TIDAK_VALID` atau `TELEPON_TIDAK_VALID`", body = Galat)))]
pub async fn ubah(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<UbahProfilReq>,
) -> Result<Response, ApiError> {
    if b.nama.is_none() && b.telepon.is_none() {
        return Err(wajib("nama", "kirim nama atau telepon"));
    }
    let uc = uc.ambil()?;
    let cmd = UbahProfilCommand {
        pengguna_id: pemanggil.id,
        nama: b.nama,
        telepon: b.telepon,
        asal: asal(&ip, &headers, &klien, None),
    };
    uc.ubah_profil.jalankan(cmd).await.map_err(galat)?;
    let profil = uc.profil_saya.jalankan(pemanggil.id).await.map_err(galat)?;
    Ok(jawab(&id, ProfilDto::from(profil)))
}

/// Ganti kata sandi
///
/// HP ini lanjut dengan token di balasan; semua perangkat lain keluar. Refresh token lama tidak bisa ditukar lagi.
/// Bila balasan ini hilang, aplikasi harus masuk lagi dengan kata sandi baru; antrean luring tidak boleh dihapus.
///
/// Setelah 5 kali `PASSWORD_LAMA_SALAH` dijawab 429 selama 15 menit.
#[utoipa::path(post, path = "/v1/auth/change-password", tag = "Profil", request_body = GantiSandiReq,
    responses(
        (status = 200, body = Data<SesiDto>),
        (status = 422, description = "`PASSWORD_LAMA_SALAH`, `PASSWORD_LEMAH`, atau `PASSWORD_SAMA`", body = Galat)))]
pub async fn ganti_sandi(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<GantiSandiReq>,
) -> Result<Response, ApiError> {
    let cmd = GantiSandiCommand {
        pemanggil: pemanggil.sesi(),
        lama: SecretString::new(b.password_lama),
        baru: SecretString::new(b.password_baru),
        asal: asal(&ip, &headers, &klien, None),
    };
    let hasil = uc.ambil()?.ganti_sandi.jalankan(cmd).await;
    let sesi = hasil.map_err(|e| match e {
        IdentitasError::KonfirmasiSalah => ApiError::new(ProblemCode::BusinessRule, "Kata sandi lama salah")
            .dengan_kode("PASSWORD_LAMA_SALAH"),
        e => galat(e),
    })?;
    Ok(rahasia(&id, SesiDto::from(sesi)))
}

/// Siapkan aplikasi autentikator
///
/// 2FA belum aktif sampai `mfa/verify` berhasil. Memanggilnya lagi mengganti rahasia yang belum dipakai.
#[utoipa::path(post, path = "/v1/auth/mfa/setup", tag = "Profil",
    responses(
        (status = 200, body = Data<RahasiaMfaDto>),
        (status = 409, description = "`MFA_SUDAH_AKTIF`", body = Galat)))]
pub async fn siapkan_mfa(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let asal = asal(&ip, &headers, &klien, None);
    let r = uc.ambil()?.siapkan_mfa.jalankan(pemanggil.id, asal).await;
    let r = r.map_err(galat)?;
    let qr =
        render_qr_svg(r.uri.expose()).map_err(|e| ApiError::new(ProblemCode::InternalError, e.to_string()));
    let isi = RahasiaMfaDto {
        qr_svg: qr?,
        secret: r.base32.expose().into(),
        otpauth_url: r.uri.expose().into(),
    };
    Ok(rahasia(&id, isi))
}

/// Aktifkan 2FA dengan kode pertama
///
/// HP ini lanjut dengan token di `sesi`; semua perangkat lain keluar. Bila balasan ini hilang, aplikasi harus masuk lagi
/// dengan 2FA, lalu membuat kode cadangan baru. Kode yang dipakai di sini tidak bisa dipakai lagi untuk masuk.
///
/// Setelah 5 kode salah dijawab 429 selama 15 menit.
#[utoipa::path(post, path = "/v1/auth/mfa/verify", tag = "Profil", request_body = KodeMfaReq,
    responses(
        (status = 200, body = Data<MfaAktifDto>),
        (status = 409, description = "`MFA_SUDAH_AKTIF`", body = Galat),
        (status = 422, description = "`MFA_KODE_SALAH`, atau `MFA_BELUM_DISIAPKAN` bila `mfa/setup` belum dipanggil", body = Galat)))]
pub async fn aktifkan_mfa(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<KodeMfaReq>,
) -> Result<Response, ApiError> {
    let cmd = AktifkanMfaCommand {
        pemanggil: pemanggil.sesi(),
        kode: SecretString::new(b.code),
        asal: asal(&ip, &headers, &klien, None),
    };
    let hasil = uc.ambil()?.aktifkan_mfa.jalankan(cmd).await.map_err(galat)?;
    Ok(rahasia(&id, MfaAktifDto::from(hasil)))
}

fn konfirmasi(
    p: &Pemanggil,
    b: SandiReq,
    ip: &Ip,
    headers: &HeaderMap,
    klien: &Klient,
) -> KonfirmasiSandiCommand {
    KonfirmasiSandiCommand {
        pengguna_id: p.id,
        sandi: SecretString::new(b.password),
        asal: asal(ip, headers, klien, None),
    }
}

/// Buat kode cadangan baru
///
/// Semua kode lama tidak berlaku lagi. Setelah 5 kali `PASSWORD_SALAH` dijawab 429 selama 15 menit.
#[utoipa::path(post, path = "/v1/auth/mfa/backup-codes", tag = "Profil", request_body = SandiReq,
    responses(
        (status = 200, body = Data<KodeCadanganDto>),
        (status = 422, description = "`PASSWORD_SALAH` atau `MFA_BELUM_AKTIF`", body = Galat)))]
pub async fn kode_cadangan(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<SandiReq>,
) -> Result<Response, ApiError> {
    let cmd = konfirmasi(&pemanggil, b, &ip, &headers, &klien);
    let kode = uc
        .ambil()?
        .kode_cadangan_baru
        .jalankan(cmd)
        .await
        .map_err(galat)?;
    Ok(rahasia(&id, KodeCadanganDto::from(kode)))
}

/// Nonaktifkan 2FA
///
/// Setelah 5 kali `PASSWORD_SALAH` dijawab 429 selama 15 menit.
#[utoipa::path(post, path = "/v1/auth/mfa/disable", tag = "Profil", request_body = SandiReq,
    responses(
        (status = 204, description = "2FA tidak aktif; kode cadangan dihapus"),
        (status = 422, description = "`PASSWORD_SALAH`, atau `MFA_DIWAJIBKAN` untuk akun yang wajib 2FA", body = Galat)))]
pub async fn nonaktifkan_mfa(
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    LimitedJson(b): LimitedJson<SandiReq>,
) -> Result<StatusCode, ApiError> {
    let cmd = konfirmasi(&pemanggil, b, &ip, &headers, &klien);
    uc.ambil()?.nonaktifkan_mfa.jalankan(cmd).await.map_err(galat)?;
    Ok(StatusCode::NO_CONTENT)
}
