//! Sending a price and the history of the officer's own prices.

mod dto;
mod errors;
pub mod rincian;

use axum::Extension;
use axum::Json;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use harga::application::ports::inbound::{
    CatatanKonflikCommand, HargaSayaQuery, HasilKirim, Kebijakan, KirimHargaCommand, UbahHargaCommand,
};
use harga::application::{HargaError, HargaUseCases};
use harga::domain::status::EntriId;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode};
use uuid::Uuid;

pub use dto::{
    CatatanReq, EntriDiubahDto, EntriDto, EntriSayaDto, KirimHargaReq, KonflikDto, RujukanDto, SayaQuery,
    TipeDto, UbahHargaReq,
};
pub(crate) use errors::{galat, konflik, wajib};
pub use rincian::{AsalDto, DetailDto, LangkahDto, VersiDto};

use crate::balasan::{Data, Halaman, IdPermintaan, Meta, Pemanggil, jawab};
use crate::ekstrak::{Jalur, Kueri, kunci_idempotensi, tanpa_kunci, versi_if_match};
use crate::galat::Galat;
use crate::klien::KlienApp;
use crate::rute::{Daftar, Siap, berizin};

const IZIN: &str = "harga.input";

pub(crate) fn rute(uc: Option<HargaUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    Daftar::default()
        .rute(
            Method::POST,
            berizin("/v1/lapangan/harga", IZIN),
            post(kirim_harga).layer(Extension(uc.clone())),
        )
        .rute(
            Method::GET,
            berizin("/v1/harga/saya", IZIN),
            get(harga_saya).layer(Extension(uc.clone())),
        )
        .rute(
            Method::PATCH,
            berizin("/v1/lapangan/harga/{id}", IZIN),
            patch(ubah_harga).layer(Extension(uc.clone())),
        )
        .rute(
            Method::POST,
            berizin("/v1/lapangan/harga/{id}/catatan", IZIN),
            post(beri_catatan).layer(Extension(uc)),
        )
}

/// `Idempotency-Key`, which must repeat `local_id` so that the queue of the phone and the server mean the same entry.
fn kunci(headers: &HeaderMap, local_id: &str) -> Result<String, ApiError> {
    let header = kunci_idempotensi(headers)?.ok_or_else(tanpa_kunci)?;
    let local = Uuid::parse_str(local_id).map_err(|_| wajib("local_id", "local_id harus UUID"))?;
    if header != local {
        return Err(wajib("local_id", "Idempotency-Key harus sama dengan local_id"));
    }
    Ok(header.to_string())
}

/// Kirim satu harga
///
/// Aman diulang dengan `Idempotency-Key` yang sama: 200 dengan entri yang sama dan header `Idempotent-Replayed: true`.
///
/// 409 `HARGA_KONFLIK` berarti petugas lain mencatat harga berbeda dalam 3 jam. Entrinya **tetap tersimpan** berstatus
/// `KONFLIK`; jangan dikirim ulang sebagai entri baru. `details` berbentuk `KonflikDto`.
///
/// 422: `KODE_ETIK_BELUM`, `TUGAS_TIDAK_COCOK`, `ACUAN_TIDAK_AKTIF`, `WAKTU_MASA_DEPAN`, `KOORDINAT_DI_LUAR_ACEH`,
/// `TIPE_BELUM_DIDUKUNG`, `KUNCI_DIPAKAI_ULANG`. Di luar radius pasar tetap diterima dengan `dalam_geofence: false`.
#[utoipa::path(post, path = "/v1/lapangan/harga", tag = "Harga", request_body = KirimHargaReq,
    params(("Idempotency-Key" = String, Header, description = "UUID, sama dengan `local_id`")),
    responses(
        (status = 201, description = "Tersimpan", body = Data<EntriDto>),
        (status = 200, description = "Kunci ini sudah pernah dikirim", body = Data<EntriDto>),
        (status = 409, description = "`HARGA_KONFLIK`; entri tersimpan", body = Galat),
        (status = 422, description = "Tidak memenuhi aturan; tidak ada yang tersimpan", body = Galat)))]
pub async fn kirim_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Extension(klien): Extension<KlienApp>,
    headers: HeaderMap,
    LimitedJson(req): LimitedJson<KirimHargaReq>,
) -> Result<Response, ApiError> {
    let cmd = KirimHargaCommand {
        petugas_id: pemanggil.id,
        pelaku: pemanggil.principal,
        kunci: Some(kunci(&headers, &req.local_id)?),
        tugas_id: req.tugas_id.clone(),
        kiriman: req.mentah()?,
        perangkat_id: klien.perangkat,
        versi_app: Some(klien.versi.to_string()),
        kebijakan: Kebijakan::Lapangan,
    };
    match uc.ambil()?.kirim.jalankan(cmd).await.map_err(galat)? {
        HasilKirim::Tersimpan(entri) => {
            let isi = Data {
                data: EntriDto::from(entri),
                meta: Meta { request_id: id },
            };
            Ok((StatusCode::CREATED, Json(isi)).into_response())
        }
        HasilKirim::Diulang(entri) => {
            let mut resp = jawab(&id, EntriDto::from(entri));
            resp.headers_mut()
                .insert("idempotent-replayed", HeaderValue::from_static("true"));
            Ok(resp)
        }
        HasilKirim::Konflik(entri, rincian, _) => Err(konflik(&entri, &rincian)),
        HasilKirim::Bentrok(_) => {
            tracing::error!("bentrok tanpa entri hanya untuk kebijakan web");
            Err(ApiError::new(
                ProblemCode::InternalError,
                "hasil kirim tidak dikenal",
            ))
        }
    }
}

/// Riwayat harga saya
///
/// Hanya entri milik pemanggil, yang terbaru dulu, apa pun perannya.
#[utoipa::path(get, path = "/v1/harga/saya", tag = "Harga", params(SayaQuery),
    responses((status = 200, body = Halaman<EntriSayaDto>)))]
pub async fn harga_saya(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Kueri(q): Kueri<SayaQuery>,
) -> Result<Response, ApiError> {
    let query = HargaSayaQuery {
        petugas_id: pemanggil.id,
        status: q.status,
        tanggal: q.tanggal,
        cursor: q.cursor,
        limit: q.limit,
    };
    let hal = uc.ambil()?.saya.jalankan(query).await.map_err(galat)?;
    let isi = Halaman {
        data: hal.entri.into_iter().map(EntriSayaDto::from).collect(),
        next_cursor: hal.next_cursor,
        meta: Meta { request_id: id },
    };
    Ok(Json(isi).into_response())
}

/// Ubah harga saya
///
/// Untuk entri `KONFLIK`, `DIAJUKAN`, atau `DRAF` (dikembalikan validator). Entri kembali `DIAJUKAN` dengan versi baru. Bila
/// harganya masih berbeda dari petugas lain, entri tidak menjadi `KONFLIK` lagi; validator yang memutuskan.
///
/// Aman diulang dengan `If-Match` yang sama: perubahan yang sudah masuk dijawab 200 dengan entri terkini.
///
/// 409 `ENTRI_TERKUNCI`: sudah divalidasi, dipublikasi, atau ditolak. 409 `VERSI_BERUBAH`: entri berubah sejak versi di
/// `If-Match`; `details.versi` berisi versi terkini. Tampilkan isi terbarunya sebelum petugas mencoba lagi.
#[utoipa::path(patch, path = "/v1/lapangan/harga/{id}", tag = "Harga", request_body = UbahHargaReq,
    params(("id" = String, Path), ("If-Match" = String, Header, description = "`\"<versi>\"` yang dilihat petugas")),
    responses(
        (status = 200, body = Data<EntriDiubahDto>),
        (status = 404, description = "Bukan entri milik pemanggil", body = Galat),
        (status = 409, description = "`ENTRI_TERKUNCI` atau `VERSI_BERUBAH`", body = Galat),
        (status = 422, description = "`ACUAN_TIDAK_AKTIF`", body = Galat)))]
pub async fn ubah_harga(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
    headers: HeaderMap,
    LimitedJson(req): LimitedJson<UbahHargaReq>,
) -> Result<Response, ApiError> {
    let cmd = UbahHargaCommand {
        petugas_id: pemanggil.id,
        pelaku: pemanggil.principal,
        id: entri_id(&entri)?,
        versi: versi_if_match(&headers)?,
        harga: req.harga,
        alasan: req.alasan,
    };
    let entri = uc.ambil()?.ubah.jalankan(cmd).await.map_err(galat)?;
    Ok(jawab(&id, EntriDiubahDto::from(entri)))
}

/// Kirim konflik dengan catatan
///
/// Harga tetap, dan entri `KONFLIK` menjadi `DIAJUKAN` dengan penjelasan untuk validator. Ulangan dengan catatan yang sama
/// dijawab 200. 409 `BUKAN_KONFLIK` bila konfliknya sudah selesai dengan cara lain.
#[utoipa::path(post, path = "/v1/lapangan/harga/{id}/catatan", tag = "Harga", request_body = CatatanReq,
    params(("id" = String, Path), ("Idempotency-Key" = String, Header, description = "UUID aksi ini di antrean")),
    responses(
        (status = 200, body = Data<EntriDiubahDto>),
        (status = 404, description = "Bukan entri milik pemanggil", body = Galat),
        (status = 409, description = "`BUKAN_KONFLIK`", body = Galat)))]
pub async fn beri_catatan(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Jalur(entri): Jalur<String>,
    headers: HeaderMap,
    LimitedJson(req): LimitedJson<CatatanReq>,
) -> Result<Response, ApiError> {
    kunci_idempotensi(&headers)?.ok_or_else(tanpa_kunci)?;
    let cmd = CatatanKonflikCommand {
        petugas_id: pemanggil.id,
        pelaku: pemanggil.principal,
        id: entri_id(&entri)?,
        catatan: req.catatan,
    };
    let entri = uc.ambil()?.catatan.jalankan(cmd).await.map_err(galat)?;
    Ok(jawab(&id, EntriDiubahDto::from(entri)))
}

fn entri_id(teks: &str) -> Result<EntriId, ApiError> {
    EntriId::parse(teks).ok_or_else(|| galat(HargaError::EntriTidakDitemukan))
}
