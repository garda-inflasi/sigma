//! Photo evidence of a price.

use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Multipart};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json};
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use http_core::{ApiError, ProblemCode, RoutePolicy};
use lapangan::MAX_PHOTO_BYTES;
use lapangan::application::ports::inbound::{FotoTercatat, Peminta, UnduhFotoQuery, UnggahFotoCommand};
use lapangan::application::{LapanganError, LapanganUseCases};
use lapangan::domain::foto::Ukuran;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::Instrument;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::balasan::{Data, IdPermintaan, Meta, Pemanggil, tag_klien};
use crate::ekstrak::{Formulir, Jalur, Kueri};
use crate::galat::Galat;
use crate::harga::wajib;
use crate::rute::{Daftar, Siap, berizin};
use crate::tugas::errors::galat;

const PATH: &str = "/v1/lapangan/harga/{id}/foto";
/// Photo with the multipart lines around it.
const MAKS_BODY: usize = MAX_PHOTO_BYTES + 64 * 1024;
/// 5 MB over a slow mobile network.
const MAKS_UNGGAH: Duration = Duration::from_secs(90);
/// Longer than the storage and the thumbnail may take together.
const MAKS_UNDUH: Duration = Duration::from_secs(45);

pub(crate) fn rute(uc: Option<LapanganUseCases>) -> Daftar {
    let uc = Siap::baru(uc);
    let unggah = RoutePolicy {
        // Read by the handler, which stops at the limit and answers with the code of the contract.
        is_streaming: true,
        body_limit_bytes: usize::MAX,
        timeout: MAKS_UNGGAH,
        ..berizin(PATH, "harga.input")
    };
    let unduh = RoutePolicy {
        timeout: MAKS_UNDUH,
        // Without `harga.validasi` a caller sees only their own photos.
        ..berizin(PATH, "harga.input|harga.lihat|harga.validasi")
    };
    // One layer with both, because the router takes only layers whose error type it knows.
    let kirim = post(unggah_foto).layer((DefaultBodyLimit::max(MAKS_BODY), Extension(uc.clone())));
    Daftar::default().rute(Method::POST, unggah, kirim).rute(
        Method::GET,
        unduh,
        get(unduh_foto).layer(Extension(uc)),
    )
}

/// Path of the photo of an entry; it needs a token.
pub(crate) fn url(entri_id: impl std::fmt::Display) -> String {
    format!("/v1/lapangan/harga/{entri_id}/foto")
}

pub(crate) fn url_thumb(entri_id: impl std::fmt::Display) -> String {
    format!("{}?ukuran=thumb", url(entri_id))
}

#[derive(Debug, ToSchema)]
#[allow(dead_code)] // Only describes the form.
pub struct FotoForm {
    /// JPEG, PNG, atau WebP; paling besar 5 MB dan 16 megapiksel.
    #[schema(value_type = String, format = Binary)]
    foto: Vec<u8>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FotoDto {
    pub foto_url: String,
    pub foto_thumb_url: String,
    pub ukuran_byte: usize,
    pub mime: String,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum UkuranDto {
    #[default]
    Asli,
    /// JPEG, sisi terpanjang 160 px, tanpa metadata.
    Thumb,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FotoKueri {
    #[serde(default)]
    #[param(inline)]
    pub ukuran: UkuranDto,
}

fn terlalu_besar() -> ApiError {
    galat(LapanganError::FotoTerlaluBesar)
}

/// `<local_id>:foto`. The content decides what a repeat is; the key ties the upload to the entry in the log.
fn kunci(headers: &HeaderMap) -> Result<Uuid, ApiError> {
    let kunci = headers.get("idempotency-key").and_then(|v| v.to_str().ok());
    let local = kunci.and_then(|v| Uuid::parse_str(v.trim().strip_suffix(":foto")?).ok());
    local.ok_or_else(|| {
        ApiError::new(
            ProblemCode::ValidationFailed,
            "header Idempotency-Key wajib berbentuk <local_id>:foto",
        )
        .dengan_kode("HEADER_WAJIB")
        .dengan_rincian(json!({ "header": "Idempotency-Key" }))
    })
}

/// The one field `foto`. Reading stops at the first byte over the limit.
async fn baca(mut formulir: Multipart) -> Result<Vec<u8>, ApiError> {
    let rusak = |e: axum::extract::multipart::MultipartError| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            terlalu_besar()
        } else {
            wajib("foto", "kiriman multipart tidak lengkap")
        }
    };
    let satu = || wajib("foto", "kiriman harus berisi tepat satu field foto");
    let mut foto: Option<Vec<u8>> = None;
    while let Some(mut field) = formulir.next_field().await.map_err(rusak)? {
        if field.name() != Some("foto") || foto.is_some() {
            return Err(satu());
        }
        let mut isi = Vec::new();
        while let Some(potong) = field.chunk().await.map_err(rusak)? {
            if isi.len() + potong.len() > MAX_PHOTO_BYTES {
                return Err(terlalu_besar());
            }
            isi.extend_from_slice(&potong);
        }
        foto = Some(isi);
    }
    foto.filter(|f| !f.is_empty()).ok_or_else(satu)
}

/// Unggah foto bukti
///
/// Kirim setelah harganya diterima. Foto yang gagal diulang sendiri; harganya tidak dikirim lagi.
///
/// Foto yang sama dengan foto terakhir entri itu dijawab 200 tanpa disimpan lagi. Foto lain menggantikannya (201), kecuali
/// entrinya sudah `DIVALIDASI` atau `DIPUBLIKASI`: 409 `ENTRI_TERKUNCI`. Foto pertama yang menyusul tetap diterima.
///
/// Mengunggah foto tidak menaikkan `versi` entri. 503 berarti boleh diulang nanti.
#[utoipa::path(post, path = "/v1/lapangan/harga/{id}/foto", tag = "Harga",
    params(("id" = i64, Path), ("Idempotency-Key" = String, Header, description = "`<local_id>:foto`")),
    request_body(content = FotoForm, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "Tersimpan", body = Data<FotoDto>),
        (status = 200, description = "Foto ini sudah tersimpan", body = Data<FotoDto>),
        (status = 404, description = "Bukan entri milik pemanggil", body = Galat),
        (status = 409, description = "`ENTRI_TERKUNCI`", body = Galat),
        (status = 413, description = "`FOTO_TERLALU_BESAR`", body = Galat),
        (status = 415, description = "`FOTO_FORMAT`; dinilai dari isi, bukan nama berkas", body = Galat),
        (status = 422, description = "`FOTO_RUSAK`", body = Galat)))]
pub async fn unggah_foto(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    Jalur(entri_id): Jalur<i64>,
    headers: HeaderMap,
    Formulir(formulir): Formulir,
) -> Result<Response, ApiError> {
    let local_id = kunci(&headers)?;
    let panjang = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok());
    if panjang
        .and_then(|v| v.parse::<usize>().ok())
        .is_some_and(|n| n > MAKS_BODY)
    {
        return Err(terlalu_besar());
    }
    let lambat = |_| ApiError::new(ProblemCode::Timeout, "unggahan terlalu lama; coba lagi");
    let isi = tokio::time::timeout(MAKS_UNGGAH, baca(formulir))
        .await
        .map_err(lambat)??;
    let ukuran_byte = isi.len();
    let cmd = UnggahFotoCommand {
        entri_id,
        petugas_id: pemanggil.id,
        pelaku: pemanggil.principal,
        isi: isi.into(),
        wajib_terbaca: true,
    };
    // A task of its own: it finishes, and cleans up, also when the phone has hung up.
    let unggah = uc.ambil()?.unggah_foto.clone();
    let span = tracing::info_span!("unggah", %local_id).or_current();
    let kerja = tokio::spawn(async move { unggah.jalankan(cmd).await }.instrument(span));
    let hasil = kerja
        .await
        .map_err(|e| ApiError::new(ProblemCode::InternalError, e.to_string()))?;
    let FotoTercatat { foto, is_baru, .. } = hasil.map_err(galat)?;
    let isi = Data {
        data: FotoDto {
            foto_url: url(entri_id),
            foto_thumb_url: url_thumb(entri_id),
            ukuran_byte,
            mime: foto.mime,
        },
        meta: Meta { request_id: id },
    };
    let status = if is_baru {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(isi)).into_response())
}

/// Foto bukti
///
/// Foto terakhir sebuah entri: milik pemanggil, atau dalam cakupan perannya bila ia punya `harga.validasi`. Selain itu 404.
/// Kirim `ETag` kembali di `If-None-Match`; foto yang diganti mendapat `ETag` baru.
#[utoipa::path(get, path = "/v1/lapangan/harga/{id}/foto", tag = "Harga",
    params(("id" = i64, Path), FotoKueri, ("If-None-Match" = Option<String>, Header, description = "`ETag` dari balasan sebelumnya")),
    responses(
        (status = 200, description = "Isi foto", content(
            (Vec<u8> = "image/jpeg"), (Vec<u8> = "image/png"), (Vec<u8> = "image/webp")),
            headers(("ETag" = String), ("Cache-Control" = String, description = "`private, max-age=86400`"))),
        (status = 304, description = "Belum berubah; tanpa body"),
        (status = 404, body = Galat)))]
pub async fn unduh_foto(
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    Jalur(entri_id): Jalur<i64>,
    Kueri(q): Kueri<FotoKueri>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let peminta = if pemanggil.principal.has_permission("harga.validasi") {
        Peminta::Validator(pemanggil.id)
    } else {
        Peminta::Pemilik(pemanggil.id)
    };
    let query = UnduhFotoQuery {
        entri_id,
        peminta,
        ukuran: match q.ukuran {
            UkuranDto::Asli => Ukuran::Asli,
            UkuranDto::Thumb => Ukuran::Thumb,
        },
        sudah_punya: tag_klien(&headers),
    };
    let foto = uc.ambil()?.unduh_foto.jalankan(query).await.map_err(galat)?;
    let mut resp = match foto.isi {
        Some(isi) => {
            let mut resp = isi.into_response();
            let mime = HeaderValue::from_str(&foto.mime);
            let mime = mime.unwrap_or(HeaderValue::from_static("application/octet-stream"));
            resp.headers_mut().insert(header::CONTENT_TYPE, mime);
            resp
        }
        None => StatusCode::NOT_MODIFIED.into_response(),
    };
    let h = resp.headers_mut();
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=86400"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline; filename=\"bukti-lapangan\""),
    );
    if let Ok(tag) = HeaderValue::from_str(&format!("\"{}\"", foto.tag)) {
        h.insert(header::ETAG, tag);
    }
    Ok(resp)
}
