//! The queue of the phone: many prices in one request, and asking which of them arrived.

mod dto;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json};
use chrono::{TimeDelta, Utc};
use harga::application::HargaUseCases;
use harga::application::ports::inbound::{
    CekKirimanQuery, HasilKirim, Kebijakan, KirimBanyakCommand, KirimHargaCommand,
};
use http::{HeaderValue, Method, StatusCode};
use http_core::{ApiError, LimitedJson, ProblemCode, RedMetrics, RoutePolicy, SISA_HEADER};
use uuid::Uuid;

pub use dto::{BatchDto, BatchReq, CekDto, CekReq, DiterimaDto, HasilItemDto};

use crate::balasan::{Data, IdPermintaan, Meta, Pemanggil, jawab};
use crate::galat::Galat;
use crate::harga::{KirimHargaReq, galat, wajib};
use crate::klien::KlienApp;
use crate::rute::{Daftar, Siap, berizin};

const IZIN: &str = "harga.input";
const MAKS_ITEM: usize = 50;
const MAKS_CEK: usize = 200;
const BATAS_BODY: usize = 256 * 1024;
const BATAS_WAKTU: Duration = Duration::from_secs(30);
/// No item is started later than this, and the 8 seconds one item may take (`http-wiring`) end before [`BATAS_WAKTU`].
const MULAI_TERAKHIR: TimeDelta = TimeDelta::seconds(20);

/// What only the queue needs besides the use cases.
#[derive(Clone, Default)]
pub struct Sinkron {
    /// Counts more requests of one account: called with the account and the number.
    pub beban: Option<BebanFn>,
    pub metrics: Option<RedMetrics>,
}

pub type BebanFn = Arc<dyn Fn(String, u64) -> SisaFuture + Send + Sync>;
/// Requests left, or seconds to wait.
pub type SisaFuture = std::pin::Pin<Box<dyn Future<Output = Result<u64, u64>> + Send>>;

impl std::fmt::Debug for Sinkron {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sinkron")
            .field("beban", &self.beban.is_some())
            .field("metrics", &self.metrics.is_some())
            .finish()
    }
}

pub(crate) fn rute(uc: Option<HargaUseCases>, sinkron: Sinkron) -> Daftar {
    let uc = Siap::baru(uc);
    Daftar::default()
        .rute(
            Method::POST,
            RoutePolicy {
                body_limit_bytes: BATAS_BODY,
                timeout: BATAS_WAKTU,
                ..berizin("/v1/lapangan/sync/batch", IZIN)
            },
            post(sync_batch).layer((Extension(uc.clone()), Extension(sinkron))),
        )
        .rute(
            Method::POST,
            berizin("/v1/lapangan/sync/cek", IZIN),
            post(sync_cek).layer(Extension(uc)),
        )
}

fn jumlah(field: &str, ada: usize, maks: usize) -> Result<(), ApiError> {
    if (1..=maks).contains(&ada) {
        Ok(())
    } else {
        Err(wajib(field, &format!("{field} harus berisi 1 hingga {maks}")))
    }
}

/// `local_id` as the phone wrote it, for the answer.
fn local_id(item: &serde_json::Value) -> Option<String> {
    item["local_id"]
        .as_str()
        .filter(|v| v.len() <= 64)
        .map(str::to_owned)
}

fn baca(
    item: serde_json::Value,
    pemanggil: &Pemanggil,
    klien: &KlienApp,
) -> Result<KirimHargaCommand, ApiError> {
    let req: KirimHargaReq = serde_json::from_value(item).map_err(|e| {
        ApiError::new(
            ProblemCode::ValidationFailed,
            format!("payload JSON tidak valid: {e}"),
        )
    })?;
    let kunci = Uuid::parse_str(&req.local_id).map_err(|_| wajib("local_id", "local_id harus UUID"))?;
    Ok(KirimHargaCommand {
        petugas_id: pemanggil.id,
        pelaku: pemanggil.principal.clone(),
        kunci: Some(kunci.to_string()),
        tugas_id: req.tugas_id.clone(),
        kiriman: req.mentah()?,
        perangkat_id: klien.perangkat,
        versi_app: Some(klien.versi.to_string()),
        kebijakan: Kebijakan::Lapangan,
    })
}

/// Kirim antrean harga
///
/// 1 sampai 50 item, isinya sama dengan `POST /v1/lapangan/harga`. Tiap item berdiri sendiri: yang gagal tidak membatalkan
/// yang lain. Item diproses dari `dicatat_pada` terlama; `hasil` berurutan sama dengan `items`. `Idempotency-Key` tidak dipakai,
/// `local_id` tiap item adalah kuncinya, jadi seluruh kiriman aman diulang kapan pun.
///
/// `status_http` dan `error` tiap item sama dengan jawaban `POST /v1/lapangan/harga`:
///
/// - 201 atau 200: tersimpan. 409 `HARGA_KONFLIK`: juga tersimpan, tunggu keputusan petugas. Jangan kirim ulang.
/// - 400 atau 422: item ini perlu diperbaiki, atau syaratnya dipenuhi dulu (`KODE_ETIK_BELUM`), sebelum dikirim lagi.
/// - 500 atau 503: belum tentu tersimpan. Kirim lagi nanti dengan `local_id` yang sama.
///
/// Batas laju menghitung tiap item sebagai satu permintaan.
#[utoipa::path(post, path = "/v1/lapangan/sync/batch", tag = "Sinkronisasi", request_body = BatchReq,
    responses(
        (status = 207, description = "Satu hasil per item", body = Data<BatchDto>),
        (status = 400, description = "Bukan JSON, kosong, atau lebih dari 50 item; tidak ada yang tersimpan", body = Galat),
        (status = 413, description = "Lebih dari 256 KB", body = Galat)))]
pub async fn sync_batch(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    Extension(sinkron): Extension<Sinkron>,
    Extension(klien): Extension<KlienApp>,
    LimitedJson(req): LimitedJson<BatchReq>,
) -> Result<Response, ApiError> {
    let mulai = Utc::now();
    jumlah("items", req.items.len(), MAKS_ITEM)?;
    let uc = uc.ambil()?;
    let sejak_online = req.sejak_online(mulai);
    // The request itself has been counted already.
    let tambahan = u64::try_from(req.items.len()).unwrap_or(u64::MAX) - 1;
    let sisa = match &sinkron.beban {
        Some(beban) if tambahan > 0 => Some(
            beban(pemanggil.id.to_string(), tambahan)
                .await
                .map_err(ApiError::rate_limited)?,
        ),
        _ => None,
    };

    let mut hasil = Vec::with_capacity(req.items.len());
    let (mut tempat, mut kiriman) = (Vec::new(), Vec::new());
    for (i, item) in req.items.into_iter().enumerate() {
        let local_id = local_id(&item);
        match baca(item, &pemanggil, &klien) {
            Ok(cmd) => {
                tempat.push((i, cmd.kiriman.dicatat_pada));
                kiriman.push(cmd);
                hasil.push(HasilItemDto::kosong(local_id));
            }
            Err(e) => hasil.push(HasilItemDto::gagal(local_id, &e, &id)),
        }
    }
    let tenggat = mulai + MULAI_TERAKHIR;
    let jawaban = uc.banyak.jalankan(KirimBanyakCommand { kiriman, tenggat }).await;
    let mut jeda = Vec::new();
    for ((i, dicatat_pada), jawaban) in tempat.into_iter().zip(jawaban) {
        let Some(h) = hasil.get_mut(i) else { continue };
        if let Ok(HasilKirim::Tersimpan(e) | HasilKirim::Konflik(e, _, false)) = &jawaban {
            jeda.extend(dicatat_pada.and_then(|p| (e.diterima_pada - p).to_std().ok()));
        }
        h.isi(jawaban, &id);
    }
    if let Some(m) = &sinkron.metrics {
        for h in &hasil {
            m.record_item(h.jenis());
        }
        // Stored for the first time; a repeated item arrived earlier. The time to store them counts as well.
        let lama = sejak_online.map(|s| s + (Utc::now() - mulai).to_std().unwrap_or_default());
        for j in jeda {
            m.record_item_delay(j);
            if let Some(lama) = lama {
                m.record_item_since_online(lama);
            }
        }
    }

    let isi = Data {
        data: BatchDto { hasil },
        meta: Meta { request_id: id },
    };
    let mut resp = (StatusCode::MULTI_STATUS, Json(isi)).into_response();
    if let Some(sisa) = sisa {
        resp.headers_mut().insert(SISA_HEADER, HeaderValue::from(sisa));
    }
    Ok(resp)
}

/// Tanya kiriman yang sudah sampai
///
/// Untuk entri yang berstatus "Mengirim" saat aplikasi dibuka lagi. 1 sampai 200 `local_id`. `belum` berisi yang tidak dikenal
/// sebagai milik pemanggil: kirim ulang. `foto_ada: false` berarti fotonya belum sampai: unggah lagi bila ada.
#[utoipa::path(post, path = "/v1/lapangan/sync/cek", tag = "Sinkronisasi", request_body = CekReq,
    responses((status = 200, body = Data<CekDto>),
              (status = 400, description = "Kosong atau lebih dari 200", body = Galat)))]
pub async fn sync_cek(
    IdPermintaan(id): IdPermintaan,
    pemanggil: Pemanggil,
    Extension(uc): Extension<Siap<HargaUseCases>>,
    LimitedJson(req): LimitedJson<CekReq>,
) -> Result<Response, ApiError> {
    jumlah("local_ids", req.local_ids.len(), MAKS_CEK)?;
    let baku = |teks: &str| Uuid::parse_str(teks).map(|u| u.to_string()).ok();
    let kunci: HashSet<String> = req.local_ids.iter().filter_map(|l| baku(l)).collect();
    let q = CekKirimanQuery {
        petugas_id: pemanggil.id,
        kunci: kunci.into_iter().collect(),
    };
    let ada = uc.ambil()?.cek.jalankan(q).await.map_err(galat)?;
    let mut ada: HashMap<String, _> = ada.into_iter().map(|e| (e.kunci.clone(), e)).collect();
    let mut hasil = CekDto::default();
    let mut sudah = HashSet::new();
    for local_id in req.local_ids {
        let kunci = baku(&local_id).unwrap_or_else(|| local_id.clone());
        if !sudah.insert(kunci.clone()) {
            continue;
        }
        match ada.remove(&kunci) {
            Some(e) => hasil.diterima.push(DiterimaDto::baru(local_id, e)),
            None => hasil.belum.push(local_id),
        }
    }
    Ok(jawab(&id, hasil))
}
