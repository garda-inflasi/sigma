//! How the caller did in a month.

mod dto;

use axum::Extension;
use axum::response::Response;
use axum::routing::get;
use http::Method;
use http_core::ApiError;
use lapangan::application::LapanganUseCases;
use lapangan::application::ports::inbound::KinerjaSayaQuery;

pub use dto::{KinerjaDto, KinerjaQuery};

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab};
use crate::ekstrak::Kueri;
use crate::rute::{Daftar, Siap, berizin};
use crate::tugas::errors::galat;

const IZIN: &str = "tugas.lihat_sendiri|tugas.kelola|dashboard.operasional";

pub(crate) fn rute(uc: Option<LapanganUseCases>) -> Daftar {
    Daftar::default().rute(
        Method::GET,
        berizin("/v1/lapangan/kinerja", IZIN),
        get(kinerja).layer(Extension(Siap::baru(uc))),
    )
}

/// Kinerja saya dalam satu bulan
///
/// Selalu tentang pemanggil sendiri, juga untuk koordinator. Persentase bernilai `null` bila belum ada yang bisa dihitung;
/// tampilkan tanda hubung, bukan 0%.
#[utoipa::path(get, path = "/v1/lapangan/kinerja", tag = "Kinerja", params(KinerjaQuery),
    responses((status = 200, body = Data<KinerjaDto>)))]
pub async fn kinerja(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    Kueri(q): Kueri<KinerjaQuery>,
) -> Result<Response, ApiError> {
    let q = KinerjaSayaQuery {
        petugas_id: pemanggil.id,
        periode: q.periode,
    };
    let hasil = uc.ambil()?.kinerja_saya.jalankan(q).await.map_err(galat)?;
    Ok(jawab(&id, KinerjaDto::from(hasil)))
}
