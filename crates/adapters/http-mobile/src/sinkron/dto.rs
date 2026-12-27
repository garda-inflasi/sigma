use std::time::Duration;

use chrono::{DateTime, Utc};
use harga::application::HargaError;
use harga::application::ports::inbound::{EntriTersimpan, HasilKirim};
use harga::application::ports::outbound::EntriDiterima;
use harga::domain::status::EntriId;
use http::StatusCode;
use http_core::{ApiError, HasilItem, ProblemCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::galat::IsiGalat;
use crate::harga::{KirimHargaReq, galat, konflik};

/// A phone that claims to be online for longer has a wrong clock.
const MAKS_ONLINE: Duration = Duration::from_secs(7 * 24 * 3600);

#[derive(Debug, Deserialize, ToSchema)]
pub struct BatchReq {
    /// Read one by one, so that one wrong item does not refuse the others.
    #[schema(value_type = Vec<KirimHargaReq>, min_items = 1, max_items = 50)]
    pub items: Vec<Value>,
    /// Kapan ponsel kembali daring sebelum kiriman ini, menurut jam ponsel. Opsional, hanya untuk mengukur lama
    /// sinkronisasi; nilai yang tidak masuk akal diabaikan dan tidak menggagalkan kiriman.
    #[schema(value_type = Option<String>, format = DateTime, example = "2026-12-26T01:30:00Z")]
    pub online_at: Option<Value>,
}

impl BatchReq {
    /// How long the phone has been online. `None` when it does not say, or its clock cannot be right.
    pub(super) fn sejak_online(&self, kini: DateTime<Utc>) -> Option<Duration> {
        let online: DateTime<Utc> = self.online_at.as_ref()?.as_str()?.parse().ok()?;
        let lama = (kini - online).to_std().ok()?;
        (lama <= MAKS_ONLINE).then_some(lama)
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HasilItemDto {
    /// Seperti yang dikirim; `null` bila tidak terbaca.
    pub local_id: Option<String>,
    /// Status yang akan dijawab `POST /v1/lapangan/harga` untuk item ini.
    #[schema(example = 201)]
    pub status_http: u16,
    /// Terisi bila entri tersimpan, juga untuk 409 `HARGA_KONFLIK`.
    #[schema(value_type = Option<String>, example = "8812")]
    pub harga_id: Option<EntriId>,
    #[schema(example = "DIAJUKAN")]
    pub status: Option<&'static str>,
    pub versi: Option<i32>,
    /// Entri ini sudah diterima sebelumnya.
    pub duplikat: bool,
    pub error: Option<IsiGalat>,
}

impl HasilItemDto {
    pub(super) fn kosong(local_id: Option<String>) -> Self {
        Self {
            local_id,
            status_http: StatusCode::INTERNAL_SERVER_ERROR.as_u16(),
            harga_id: None,
            status: None,
            versi: None,
            duplikat: false,
            error: None,
        }
    }

    pub(super) fn gagal(local_id: Option<String>, e: &ApiError, request_id: &str) -> Self {
        let mut h = Self::kosong(local_id);
        h.tolak(e, request_id);
        h
    }

    fn tolak(&mut self, e: &ApiError, request_id: &str) {
        self.status_http = e.code.status().as_u16();
        self.error = Some(IsiGalat::baru(e, request_id));
    }

    fn entri(&mut self, status: StatusCode, e: &EntriTersimpan) {
        self.status_http = status.as_u16();
        self.harga_id = Some(e.id);
        self.status = Some(e.status.nama());
        self.versi = Some(e.versi);
    }

    pub(super) fn isi(&mut self, jawaban: Result<HasilKirim, HargaError>, request_id: &str) {
        match jawaban {
            Ok(HasilKirim::Tersimpan(e)) => self.entri(StatusCode::CREATED, &e),
            Ok(HasilKirim::Diulang(e)) => {
                self.entri(StatusCode::OK, &e);
                self.duplikat = true;
            }
            Ok(HasilKirim::Konflik(e, rincian, diulang)) => {
                self.entri(StatusCode::CONFLICT, &e);
                self.tolak(&konflik(&e, &rincian), request_id);
                self.duplikat = diulang;
            }
            Ok(HasilKirim::Bentrok(_)) => {
                let e = ApiError::new(ProblemCode::InternalError, "bentrok hanya untuk kebijakan web");
                self.tolak(&e, request_id);
            }
            Err(e) => self.tolak(&galat(e), request_id),
        }
    }

    pub(super) fn jenis(&self) -> HasilItem {
        match self.status_http {
            _ if self.duplikat => HasilItem::Ulangan,
            200..=299 => HasilItem::Baru,
            409 => HasilItem::Konflik,
            400..=499 => HasilItem::Ditolak,
            _ => HasilItem::Gagal,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchDto {
    pub hasil: Vec<HasilItemDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CekReq {
    #[schema(min_items = 1, max_items = 200)]
    pub local_ids: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DiterimaDto {
    pub local_id: String,
    #[schema(value_type = String, example = "8812")]
    pub harga_id: EntriId,
    #[schema(example = "DIAJUKAN")]
    pub status: &'static str,
    pub versi: i32,
    pub foto_ada: bool,
}

impl DiterimaDto {
    pub(super) fn baru(local_id: String, e: EntriDiterima) -> Self {
        Self {
            local_id,
            harga_id: e.id,
            status: e.status.nama(),
            versi: e.versi,
            foto_ada: e.ada_foto,
        }
    }
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct CekDto {
    pub diterima: Vec<DiterimaDto>,
    pub belum: Vec<String>,
}
