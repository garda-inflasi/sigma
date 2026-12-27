//! Tasks of the signed-in officer.

mod dto;
pub(crate) mod errors;

use axum::Extension;
use axum::response::Response;
use axum::routing::{get, post};
use http::{HeaderMap, Method};
use http_core::{ApiError, LimitedJson, RoutePolicy};
use lapangan::application::LapanganUseCases;
use lapangan::application::ports::inbound::{DetailTugasQuery, SelesaikanTugasCommand, TugasSayaQuery};
use lapangan::domain::tugas::{Cakupan, StatusTugas};

pub use dto::{DetailTugasDto, SelesaiDto, SelesaikanReq, TugasDto, TugasSayaKueri};
use errors::galat;

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab, jawab_bersyarat, versi_isi};
use crate::ekstrak::{Jalur, Kueri};
use crate::harga::wajib;
use crate::rute::{Daftar, Siap, berizin};

const IZIN: &str = "tugas.lihat_sendiri|tugas.kelola";
/// 500 ids fit well within this.
const BATAS_BODY_SELESAI: usize = 256 * 1024;

pub(crate) fn rute(uc: Option<LapanganUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    let selesai = RoutePolicy {
        body_limit_bytes: BATAS_BODY_SELESAI,
        ..berizin("/v1/lapangan/tugas/bulk", IZIN)
    };
    Daftar::default()
        .rute(
            Method::GET,
            berizin("/v1/lapangan/tugas/saya", IZIN),
            get(tugas_saya).layer(Extension(uc.clone())),
        )
        .rute(
            Method::GET,
            berizin("/v1/lapangan/tugas/{id}", IZIN),
            get(detail_tugas).layer(Extension(uc.clone())),
        )
        .rute(Method::POST, selesai, post(selesaikan_tugas).layer(Extension(uc)))
}

/// Tugas saya
///
/// Hanya tugas milik pemanggil, juga untuk koordinator. Yang selesai di akhir, sisanya menurut tenggat.
/// `TERLAMBAT` mengikuti jam server, jadi `ETag` bisa berubah walau tidak ada yang mengubah tugasnya.
#[utoipa::path(get, path = "/v1/lapangan/tugas/saya", tag = "Tugas",
    params(TugasSayaKueri, ("If-None-Match" = Option<String>, Header, description = "`ETag` dari balasan sebelumnya")),
    responses(
        (status = 200, body = Data<Vec<TugasDto>>, headers(("ETag" = String, description = "Hash isi balasan"))),
        (status = 304, description = "Belum berubah; tanpa body")))]
pub async fn tugas_saya(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    headers: HeaderMap,
    Kueri(q): Kueri<TugasSayaKueri>,
) -> Result<Response, ApiError> {
    let query = TugasSayaQuery {
        cakupan: Cakupan::milik(pemanggil.id),
        status: q.status,
    };
    let semua = uc.ambil()?.tugas_saya.jalankan(query).await.map_err(galat)?;
    let isi = semua
        .into_iter()
        .map(TugasDto::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let versi = versi_isi(&isi)?;
    Ok(jawab_bersyarat(&headers, &id, &versi, isi))
}

/// Detail tugas
///
/// Tugas orang lain dijawab 404.
#[utoipa::path(get, path = "/v1/lapangan/tugas/{id}", tag = "Tugas", params(("id" = String, Path)),
    responses((status = 200, body = Data<DetailTugasDto>), (status = 404, body = crate::galat::Galat)))]
pub async fn detail_tugas(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    Jalur(rujukan): Jalur<String>,
) -> Result<Response, ApiError> {
    let query = DetailTugasQuery {
        cakupan: Cakupan::milik(pemanggil.id),
        rujukan,
    };
    let (tugas, rincian) = uc.ambil()?.detail_tugas.jalankan(query).await.map_err(galat)?;
    let isi = DetailTugasDto {
        tugas: tugas.try_into()?,
        rincian_komoditas: rincian.into_iter().map(Into::into).collect(),
    };
    Ok(jawab(&id, isi))
}

/// Tandai tugas selesai
///
/// 1 sampai 500 tugas. Yang tidak bisa diselesaikan dilewati dengan alasannya; yang lain tetap selesai. Aman diulang:
/// tugas yang sudah selesai dilewati dengan `SUDAH_SELESAI`.
#[utoipa::path(post, path = "/v1/lapangan/tugas/bulk", tag = "Tugas", request_body = SelesaikanReq,
    responses((status = 200, body = Data<SelesaiDto>)))]
pub async fn selesaikan_tugas(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    LimitedJson(req): LimitedJson<SelesaikanReq>,
) -> Result<Response, ApiError> {
    if req.status != StatusTugas::Selesai.nama() {
        return Err(wajib("status", "status harus SELESAI"));
    }
    let cmd = SelesaikanTugasCommand {
        aktor_id: pemanggil.id,
        cakupan: Cakupan::milik(pemanggil.id),
        pelaku: pemanggil.principal,
        tugas_ids: req.tugas_ids,
    };
    let hasil = uc.ambil()?.selesaikan_tugas.jalankan(cmd).await.map_err(galat)?;
    Ok(jawab(&id, SelesaiDto::from(hasil)))
}
