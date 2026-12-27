use chrono::{DateTime, Utc};
use http_core::ApiError;
use lapangan::application::ports::inbound::{HasilSelesai, TugasTerbaca};
use lapangan::application::ports::outbound::RincianKomoditas;
use lapangan::domain::tugas::TugasId;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::harga::{RujukanDto, TipeDto};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TugasSayaKueri {
    /// `BELUM`, `BERJALAN`, `TERLAMBAT`, `SELESAI`; beberapa sekaligus dipisah koma. Kosong berarti semua.
    #[param(example = "BELUM,TERLAMBAT")]
    pub status: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TugasDto {
    #[schema(value_type = String, example = "118")]
    pub id: TugasId,
    /// Kode lama, mis. `TGS-0118`.
    pub kode: Option<String>,
    pub judul: String,
    pub pasar: RujukanDto,
    pub tipe_pencatatan: TipeDto,
    pub tenggat: DateTime<Utc>,
    /// `BELUM`, `BERJALAN`, `TERLAMBAT`, atau `SELESAI`.
    #[schema(example = "BERJALAN")]
    pub status: &'static str,
    pub jumlah_selesai: i32,
    pub target: i32,
}

impl TryFrom<TugasTerbaca> for TugasDto {
    type Error = ApiError;

    fn try_from(t: TugasTerbaca) -> Result<Self, ApiError> {
        let status = t.status.nama();
        let t = t.tugas;
        let tipe_pencatatan = TipeDto::dari_nama(&t.tipe)?;
        Ok(Self {
            id: t.id,
            kode: t.kode,
            judul: t.judul,
            pasar: RujukanDto {
                id: t.pasar_id,
                nama: t.pasar_nama,
            },
            tipe_pencatatan,
            tenggat: t.tenggat,
            status,
            jumlah_selesai: t.jumlah_selesai,
            target: t.target,
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DetailTugasDto {
    #[serde(flatten)]
    pub tugas: TugasDto,
    /// Sesuai urutan di tugas.
    pub rincian_komoditas: Vec<RincianDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RincianDto {
    pub komoditas_id: String,
    pub nama: String,
    pub satuan: String,
    /// Benar bila sudah ada harga untuk tugas ini, apa pun statusnya.
    pub terisi: bool,
    /// Entri terbaru komoditas ini di tugas ini.
    pub harga_id: Option<String>,
    /// `DITOLAK` berarti perlu dicatat ulang; `KONFLIK` berarti perlu dicek.
    pub status_harga: Option<String>,
}

impl From<RincianKomoditas> for RincianDto {
    fn from(r: RincianKomoditas) -> Self {
        let (harga_id, status_harga) = r.harga.map(|h| (h.id.to_string(), h.status)).unzip();
        Self {
            komoditas_id: r.kode,
            nama: r.nama,
            satuan: r.satuan,
            terisi: harga_id.is_some(),
            harga_id,
            status_harga,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SelesaikanReq {
    #[schema(min_items = 1, max_items = 500)]
    pub tugas_ids: Vec<String>,
    /// Selalu `SELESAI`.
    #[schema(example = "SELESAI")]
    pub status: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DilewatiDto {
    pub id: String,
    /// `BELUM_LENGKAP`, `TIDAK_DITEMUKAN`, atau `SUDAH_SELESAI`.
    #[schema(example = "BELUM_LENGKAP")]
    pub code: &'static str,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SelesaiDto {
    #[schema(value_type = Vec<String>)]
    pub diperbarui: Vec<TugasId>,
    pub dilewati: Vec<DilewatiDto>,
}

impl From<HasilSelesai> for SelesaiDto {
    fn from(h: HasilSelesai) -> Self {
        let dilewati = h.dilewati.into_iter().map(|(id, alasan)| DilewatiDto {
            id,
            code: alasan.nama(),
        });
        Self {
            diperbarui: h.diperbarui,
            dilewati: dilewati.collect(),
        }
    }
}
