use chrono::{DateTime, Utc};
use http_core::ApiError;
use lapangan::domain::acuan::{Acuan, KomoditasAcuan, PasarAcuan};
use serde::Serialize;
use utoipa::ToSchema;

use crate::harga::TipeDto;

#[derive(Debug, Serialize, ToSchema)]
pub struct AcuanDto {
    #[schema(example = "3f9a1c0be2d47a56")]
    pub versi: String,
    /// Waktu data ini dihitung; tidak ikut menentukan `versi`.
    pub dibuat_pada: DateTime<Utc>,
    #[serde(flatten)]
    pub isi: IsiAcuanDto,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IsiAcuanDto {
    pub pasar: Vec<PasarDto>,
    pub komoditas: Vec<KomoditasDto>,
    pub median_7_hari: Vec<MedianDto>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PasarDto {
    pub id: String,
    pub nama: String,
    /// Kode BPS kabupaten atau kota.
    #[schema(example = "1171")]
    pub kabupaten: String,
    pub lat: f64,
    pub lng: f64,
    pub radius_m: i32,
}

impl From<PasarAcuan> for PasarDto {
    fn from(p: PasarAcuan) -> Self {
        Self {
            id: p.kode,
            nama: p.nama,
            kabupaten: p.kabupaten_kode,
            lat: p.lat,
            lng: p.lng,
            radius_m: p.radius_meter,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KomoditasDto {
    pub id: String,
    pub nama: String,
    pub satuan: String,
}

impl From<KomoditasAcuan> for KomoditasDto {
    fn from(k: KomoditasAcuan) -> Self {
        Self {
            id: k.kode,
            nama: k.nama,
            satuan: k.satuan,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MedianDto {
    pub pasar_id: String,
    pub komoditas_id: String,
    pub tipe: TipeDto,
    pub median: i64,
    /// Jumlah harga di balik median, menurut `cakupan`.
    pub sampel: i64,
    /// `PASAR` atau `KABUPATEN`.
    #[schema(example = "PASAR")]
    pub cakupan: &'static str,
}

impl TryFrom<Acuan> for IsiAcuanDto {
    type Error = ApiError;

    fn try_from(a: Acuan) -> Result<Self, ApiError> {
        let median = a.median.into_iter().map(|m| {
            Ok(MedianDto {
                pasar_id: m.pasar_id,
                komoditas_id: m.komoditas_kode,
                tipe: TipeDto::dari_nama(&m.tipe)?,
                median: m.median,
                sampel: m.jumlah,
                cakupan: m.cakupan.nama(),
            })
        });
        Ok(Self {
            pasar: a.pasar.into_iter().map(Into::into).collect(),
            komoditas: a.komoditas.into_iter().map(Into::into).collect(),
            median_7_hari: median.collect::<Result<_, ApiError>>()?,
        })
    }
}
