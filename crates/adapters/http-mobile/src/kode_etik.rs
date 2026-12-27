//! The code of ethics and the agreement to it.

mod dto;

use axum::Extension;
use axum::response::Response;
use axum::routing::{get, post};
use http::{HeaderMap, Method};
use http_core::{ApiError, LimitedJson};
use kernel::validate_code;
use lapangan::application::LapanganUseCases;
use lapangan::application::ports::inbound::SetujuiKodeEtikCommand;

pub use dto::{KodeEtikDto, PersetujuanDto, PoinDto, SetujuReq};

use crate::balasan::{Data, IdPermintaan, Pemanggil, jawab, jawab_bersyarat, versi_isi};
use crate::ekstrak::kunci_idempotensi;
use crate::galat::Galat;
use crate::harga::wajib;
use crate::rute::{Daftar, Siap, berizin};
use crate::tugas::errors::galat;

const IZIN: &str = "harga.input|tugas.lihat_sendiri|tugas.kelola";

pub(crate) fn rute(uc: Option<LapanganUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    Daftar::default()
        .rute(
            Method::GET,
            berizin("/v1/lapangan/kode-etik", IZIN),
            get(kode_etik).layer(Extension(uc.clone())),
        )
        .rute(
            Method::POST,
            berizin("/v1/lapangan/kode-etik/setuju", IZIN),
            post(setujui).layer(Extension(uc)),
        )
}

/// Kode etik yang berlaku
///
/// `disetujui_pada` ikut menentukan `ETag`, jadi simpan `ETag` per akun. 404 berarti tidak ada kode etik yang berlaku;
/// harga tetap diterima.
#[utoipa::path(get, path = "/v1/lapangan/kode-etik", tag = "Kode etik",
    params(("If-None-Match" = Option<String>, Header, description = "`ETag` dari balasan sebelumnya")),
    responses(
        (status = 200, body = Data<KodeEtikDto>, headers(("ETag" = String, description = "Kirim kembali apa adanya di `If-None-Match`"))),
        (status = 304, description = "Belum berubah; tanpa body"),
        (status = 404, body = Galat)))]
pub async fn kode_etik(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let kode = uc.ambil()?.kode_etik_aktif.jalankan(pemanggil.id).await;
    let isi = KodeEtikDto::from(kode.map_err(galat)?);
    let versi = versi_isi(&isi)?;
    Ok(jawab_bersyarat(&headers, &id, &versi, isi))
}

/// Setujui kode etik
///
/// Aman diulang: waktunya tetap waktu persetujuan pertama.
///
/// **Urutan antrean.** Kirim persetujuan sebelum harga. Harga yang ditolak 422 `KODE_ETIK_BELUM` dikirim ulang dengan kunci
/// yang sama setelah persetujuan berhasil; ini pengecualian dari aturan bahwa galat 4xx tidak diulang otomatis.
///
/// 422 `KODE_ETIK_VERSI_LAMA`: versi itu tidak berlaku. `details.versi_aktif` berisi versi yang harus dibaca dan disetujui,
/// atau `null` bila tidak ada.
#[utoipa::path(post, path = "/v1/lapangan/kode-etik/setuju", tag = "Kode etik", request_body = SetujuReq,
    params(("Idempotency-Key" = Option<String>, Header, description = "UUID; tidak wajib karena persetujuan memang aman diulang")),
    responses(
        (status = 200, body = Data<PersetujuanDto>),
        (status = 422, description = "`KODE_ETIK_VERSI_LAMA`", body = Galat)))]
pub async fn setujui(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    headers: HeaderMap,
    LimitedJson(req): LimitedJson<SetujuReq>,
) -> Result<Response, ApiError> {
    kunci_idempotensi(&headers)?;
    let cmd = SetujuiKodeEtikCommand {
        pengguna_id: pemanggil.id,
        pelaku: pemanggil.principal,
        versi: validate_code("versi", &req.versi, 1, 32).map_err(|_| wajib("versi", "versi tidak valid"))?,
    };
    let hasil = uc.ambil()?.setujui_kode_etik.jalankan(cmd).await;
    Ok(jawab(&id, PersetujuanDto::from(hasil.map_err(galat)?)))
}
