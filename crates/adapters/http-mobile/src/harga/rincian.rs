//! One entry in detail: its status history, its versions and where it came from.

mod dto;

use axum::Extension;
use axum::response::Response;
use axum::routing::get;
use harga::application::HargaUseCases;
use harga::application::ports::inbound::EntriQuery;
use http::Method;
use http_core::ApiError;

pub use dto::{AsalDto, DetailDto, LangkahDto, VersiDto};

use super::entri_id;
use super::errors::galat;
use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab};
use crate::ekstrak::Jalur;
use crate::galat::Galat;
use crate::rute::{Daftar, Siap, berizin};

/// Sees the entries of others, within the scope of the role. Everybody else only their own.
const LIHAT: &str = "harga.lihat";
const IZIN: &str = "harga.lihat|harga.input";

pub(crate) fn rute(uc: Option<HargaUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    Daftar::default()
        .rute(
            Method::GET,
            berizin("/v1/harga/{id}", IZIN),
            get(detail_harga).layer(Extension(uc.clone())),
        )
        .rute(
            Method::GET,
            berizin("/v1/harga/{id}/riwayat", IZIN),
            get(riwayat_harga).layer(Extension(uc.clone())),
        )
        .rute(
            Method::GET,
            berizin("/v1/harga/{id}/versi", IZIN),
            get(versi_harga).layer(Extension(uc.clone())),
        )
        .rute(
            Method::GET,
            berizin("/v1/harga/{id}/lineage", IZIN),
            get(asal_harga).layer(Extension(uc)),
        )
}

fn query(pemanggil: &Pemanggil, id: &str) -> Result<EntriQuery, ApiError> {
    Ok(EntriQuery {
        id: entri_id(id)?,
        pemanggil_id: pemanggil.id,
        lihat_semua: pemanggil.principal.permissions.iter().any(|p| p == LIHAT),
    })
}

/// Detail harga
///
/// Tanpa izin `harga.lihat`, hanya entri milik pemanggil. `pembanding` hanya diisi untuk entri `KONFLIK`, dan `null` bila
/// harga petugas lain itu sudah tidak berbeda lagi.
#[utoipa::path(get, path = "/v1/harga/{id}", tag = "Harga", params(("id" = String, Path)),
    responses((status = 200, body = Data<DetailDto>),
              (status = 404, description = "Tidak ada atau di luar cakupan", body = Galat)))]
pub async fn detail_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
) -> Result<Response, ApiError> {
    let q = query(&pemanggil, &entri)?;
    let detail = uc.ambil()?.detail.jalankan(q).await.map_err(galat)?;
    Ok(jawab(&id, DetailDto::from(detail)))
}

/// Perjalanan status
///
/// Terlama dulu. `oleh` berisi peran (`Petugas`, `Validator`, `Penerbit`, `Pengelola`, `Sistem`), atau nama bila pemanggil
/// punya izin `harga.lihat`.
#[utoipa::path(get, path = "/v1/harga/{id}/riwayat", tag = "Harga", params(("id" = String, Path)),
    responses((status = 200, body = Data<Vec<LangkahDto>>),
              (status = 404, description = "Tidak ada atau di luar cakupan", body = Galat)))]
pub async fn riwayat_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
) -> Result<Response, ApiError> {
    let q = query(&pemanggil, &entri)?;
    let langkah = uc.ambil()?.riwayat.jalankan(q).await.map_err(galat)?;
    Ok(jawab(
        &id,
        langkah.into_iter().map(LangkahDto::from).collect::<Vec<_>>(),
    ))
}

/// Versi harga
///
/// Terlama dulu.
#[utoipa::path(get, path = "/v1/harga/{id}/versi", tag = "Harga", params(("id" = String, Path)),
    responses((status = 200, body = Data<Vec<VersiDto>>),
              (status = 404, description = "Tidak ada atau di luar cakupan", body = Galat)))]
pub async fn versi_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
) -> Result<Response, ApiError> {
    let q = query(&pemanggil, &entri)?;
    let versi = uc.ambil()?.versi.jalankan(q).await.map_err(galat)?;
    Ok(jawab(
        &id,
        versi.into_iter().map(VersiDto::from).collect::<Vec<_>>(),
    ))
}

/// Asal data
///
/// Entri lama tanpa data perangkat berisi `null`.
#[utoipa::path(get, path = "/v1/harga/{id}/lineage", tag = "Harga", params(("id" = String, Path)),
    responses((status = 200, body = Data<AsalDto>),
              (status = 404, description = "Tidak ada atau di luar cakupan", body = Galat)))]
pub async fn asal_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
) -> Result<Response, ApiError> {
    let q = query(&pemanggil, &entri)?;
    let asal = uc.ambil()?.asal.jalankan(q).await.map_err(galat)?;
    Ok(jawab(&id, AsalDto::from(asal)))
}
