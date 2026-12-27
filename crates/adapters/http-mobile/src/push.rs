//! Phones that receive notifications.

mod dto;

use axum::Extension;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, post};
use http::{Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RoutePolicy};
use notifikasi::application::ports::inbound::{DaftarPerangkatCommand, HapusPerangkatCommand};
use notifikasi::application::{NotifikasiError, NotifikasiUseCases};
use uuid::Uuid;

pub use dto::{PerangkatPushDto, TokenPushReq};

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab};
use crate::ekstrak::Jalur;
use crate::galat::{Galat, dari_repo};
use crate::harga::wajib;
use crate::masuk::Klient;
use crate::rute::{Daftar, Siap};

type Uc = Extension<Siap<NotifikasiUseCases>>;

pub(crate) fn rute(uc: Option<NotifikasiUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    Daftar::default()
        .rute(
            Method::POST,
            RoutePolicy::bearer("/v1/devices/push-token"),
            post(daftar).layer(Extension(uc.clone())),
        )
        .rute(
            Method::DELETE,
            RoutePolicy::bearer("/v1/devices/push-token/{id}"),
            delete(hapus).layer(Extension(uc)),
        )
}

fn galat(e: NotifikasiError) -> ApiError {
    match e {
        NotifikasiError::Validasi(v) => wajib(v.field, &v.violation),
        NotifikasiError::SesiBerakhir => ApiError::new(ProblemCode::Unauthorized, e.to_string()),
        NotifikasiError::PerangkatTidakAda => ApiError::new(ProblemCode::NotFound, e.to_string()),
        NotifikasiError::Repo(e) => dari_repo(&e),
    }
}

/// Daftarkan token push
///
/// Panggil setelah masuk dan setiap kali token berganti. Satu HP satu baris; mendaftar ulang mengganti token, topik, dan
/// sesinya. Token atau HP yang sebelumnya dipakai akun lain berpindah ke akun ini.
///
/// **Isi pesan.** `data.type` satu dari jenis di `topik`, `data.id` ID tugas, harga, atau versi kode etik, dan
/// `data.kunci` sama untuk kiriman ulang: abaikan pesan yang kuncinya sudah pernah diterima. Buka
/// `gardalapangan://tugas/{id}` atau `gardalapangan://riwayat/{id}`, lalu ambil rinciannya lewat API.
///
/// Antara pukul 21.00 dan 06.00 WIB hanya `TUGAS_TENGGAT` yang dikirim; sisanya menunggu pagi.
#[utoipa::path(post, path = "/v1/devices/push-token", tag = "Notifikasi", request_body = TokenPushReq,
    responses(
        (status = 200, description = "HP ini sudah terdaftar; tokennya diperbarui", body = Data<PerangkatPushDto>),
        (status = 201, description = "HP baru", body = Data<PerangkatPushDto>)))]
pub async fn daftar(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    klien: Klient,
    LimitedJson(req): LimitedJson<TokenPushReq>,
) -> Result<Response, ApiError> {
    if klien.and_then(|k| k.0.perangkat) != Some(req.device_id) {
        return Err(wajib(
            "device_id",
            "device_id harus sama dengan header X-Device-Id",
        ));
    }
    let cmd = DaftarPerangkatCommand {
        pengguna_id: pemanggil.id,
        sesi_id: pemanggil.sesi().sesi_id,
        pelaku: pemanggil.principal,
        perangkat_id: req.device_id,
        platform: req.platform,
        token: req.token,
        topik: req.topik,
    };
    let hasil = uc.ambil()?.daftar_perangkat.jalankan(cmd).await.map_err(galat)?;
    let status = if hasil.is_baru {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, jawab(&id, PerangkatPushDto { id: hasil.id })).into_response())
}

/// Hapus token push
///
/// Panggil sebelum `logout`. Bila tidak sempat, keluar tetap menghentikan notifikasi ke HP ini.
#[utoipa::path(delete, path = "/v1/devices/push-token/{id}", tag = "Notifikasi",
    params(("id" = Uuid, Path, description = "`id` dari pendaftaran")),
    responses(
        (status = 204, description = "Token dihapus"),
        (status = 404, description = "Tidak ada atau milik akun lain", body = Galat)))]
pub async fn hapus(
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    Jalur(id): Jalur<Uuid>,
) -> Result<StatusCode, ApiError> {
    let cmd = HapusPerangkatCommand {
        pengguna_id: pemanggil.id,
        pelaku: pemanggil.principal,
        id,
    };
    let hasil = uc.ambil()?.hapus_perangkat.jalankan(cmd).await;
    hasil.map(|()| StatusCode::NO_CONTENT).map_err(galat)
}
