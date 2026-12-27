//! Devices that are signed in, and what happened on the account.

mod dto;

use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json};
use http::{HeaderMap, Method, StatusCode};
use http_core::{ApiError, RoutePolicy};
use identity::application::IdentitasUseCases;
use identity::application::ports::inbound::{HalamanRiwayat, RiwayatQuery};
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

pub use dto::{AktivitasDto, DicabutDto, HalamanQuery, KejadianDto, SesiPerangkatDto};

use crate::balasan::{Data, Halaman, IdPermintaan, Meta, Pemanggil, jawab};
use crate::ekstrak::{Jalur, Kueri};
use crate::galat::Galat;
use crate::masuk::errors::galat;
use crate::masuk::{Ip, Klient, asal};
use crate::rute::{Daftar, Siap};

type Uc = Extension<Siap<IdentitasUseCases>>;

pub(crate) fn rute(uc: Option<IdentitasUseCases>) -> Daftar {
    let mut r = Daftar::default();
    for (metode, path, handler) in [
        (Method::GET, "/v1/auth/sessions", get(daftar)),
        (Method::DELETE, "/v1/auth/sessions/{id}", delete(cabut)),
        (Method::POST, "/v1/auth/sessions/revoke-others", post(cabut_lain)),
        (Method::GET, "/v1/auth/me/riwayat-sesi", get(riwayat_masuk)),
        (Method::GET, "/v1/auth/me/aktivitas", get(aktivitas)),
    ] {
        r = r.rute(metode, RoutePolicy::bearer(path), handler);
    }
    r.router = r.router.layer(Extension(Siap::baru(uc)));
    r
}

/// Perangkat yang sedang masuk
///
/// HP dan web, yang terakhir dipakai lebih dulu.
#[utoipa::path(get, path = "/v1/auth/sessions", tag = "Perangkat",
    responses((status = 200, body = Data<Vec<SesiPerangkatDto>>)))]
pub async fn daftar(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
) -> Result<Response, ApiError> {
    let semua = uc
        .ambil()?
        .daftar_sesi
        .jalankan(pemanggil.sesi())
        .await
        .map_err(galat)?;
    let isi: Vec<_> = semua.into_iter().map(SesiPerangkatDto::from).collect();
    Ok(jawab(&id, isi))
}

/// Keluarkan satu perangkat
///
/// Tokennya langsung ditolak dan token push-nya dihapus. Untuk HP ini sendiri pakai `logout`.
#[utoipa::path(delete, path = "/v1/auth/sessions/{id}", tag = "Perangkat",
    params(("id" = Uuid, Path, description = "`id` dari daftar perangkat")),
    responses(
        (status = 204, description = "Perangkat keluar"),
        (status = 404, description = "Tidak ada, sudah berakhir, atau milik akun lain", body = Galat),
        (status = 409, description = "`SESI_SEDANG_DIPAKAI`", body = Galat)))]
pub async fn cabut(
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
    Jalur(sesi): Jalur<Uuid>,
) -> Result<StatusCode, ApiError> {
    let asal = asal(&ip, &headers, &klien, None);
    let hasil = uc
        .ambil()?
        .cabut_sesi
        .jalankan(pemanggil.sesi(), sesi, asal)
        .await;
    hasil.map(|()| StatusCode::NO_CONTENT).map_err(galat)
}

/// Keluarkan semua perangkat lain
#[utoipa::path(post, path = "/v1/auth/sessions/revoke-others", tag = "Perangkat",
    responses((status = 200, body = Data<DicabutDto>)))]
pub async fn cabut_lain(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    ip: Ip,
    klien: Klient,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let asal = asal(&ip, &headers, &klien, None);
    let hasil = uc.ambil()?.cabut_sesi_lain.jalankan(pemanggil.sesi(), asal).await;
    Ok(jawab(
        &id,
        DicabutDto {
            dicabut: hasil.map_err(galat)?,
        },
    ))
}

fn halaman<T, D: From<T> + Serialize + ToSchema>(id: String, h: HalamanRiwayat<T>) -> Response {
    Json(Halaman {
        data: h.isi.into_iter().map(D::from).collect(),
        next_cursor: h.next_cursor,
        meta: Meta { request_id: id },
    })
    .into_response()
}

fn query(pemanggil: &Pemanggil, q: HalamanQuery) -> RiwayatQuery {
    RiwayatQuery {
        pengguna_id: pemanggil.id,
        cursor: q.cursor,
        limit: q.limit,
    }
}

/// Riwayat login
///
/// Terbaru dulu. `REFRESH` muncul paling banyak sekali per sesi, pada waktu terakhir dipakai.
#[utoipa::path(get, path = "/v1/auth/me/riwayat-sesi", tag = "Perangkat", params(HalamanQuery),
    responses((status = 200, body = Halaman<KejadianDto>)))]
pub async fn riwayat_masuk(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    Kueri(q): Kueri<HalamanQuery>,
) -> Result<Response, ApiError> {
    let hal = uc.ambil()?.riwayat_masuk.jalankan(query(&pemanggil, q)).await;
    Ok(halaman::<_, KejadianDto>(id, hal.map_err(galat)?))
}

/// Riwayat aktivitas
///
/// Yang dilakukan akun ini, dan yang dilakukan admin terhadapnya. Tampilkan `ringkasan`; daftar kode `aksi` bisa bertambah.
#[utoipa::path(get, path = "/v1/auth/me/aktivitas", tag = "Perangkat", params(HalamanQuery),
    responses((status = 200, body = Halaman<AktivitasDto>)))]
pub async fn aktivitas(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Uc,
    Kueri(q): Kueri<HalamanQuery>,
) -> Result<Response, ApiError> {
    let hal = uc.ambil()?.riwayat_aktivitas.jalankan(query(&pemanggil, q)).await;
    Ok(halaman::<_, AktivitasDto>(id, hal.map_err(galat)?))
}
