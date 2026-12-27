use chrono::{DateTime, Utc};
use lapangan::application::ports::inbound::Persetujuan;
use lapangan::domain::kode_etik::{KodeEtik, Poin, pecah_poin};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct PoinDto {
    /// `null` bila poin itu tidak berjudul.
    pub judul: Option<String>,
    pub isi: String,
}

impl From<Poin> for PoinDto {
    fn from(p: Poin) -> Self {
        Self {
            judul: p.judul,
            isi: p.isi,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KodeEtikDto {
    #[schema(example = "v1.0")]
    pub versi: String,
    pub judul: String,
    pub poin: Vec<PoinDto>,
    /// Waktu pemanggil menyetujui versi ini; `null` bila belum.
    pub disetujui_pada: Option<DateTime<Utc>>,
}

impl From<KodeEtik> for KodeEtikDto {
    fn from(k: KodeEtik) -> Self {
        Self {
            poin: pecah_poin(&k.isi).into_iter().map(Into::into).collect(),
            versi: k.versi,
            judul: k.judul,
            disetujui_pada: k.disetujui_pada,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetujuReq {
    /// Versi yang dibaca petugas.
    #[schema(example = "v1.0")]
    pub versi: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PersetujuanDto {
    pub versi: String,
    pub disetujui_pada: DateTime<Utc>,
}

impl From<Persetujuan> for PersetujuanDto {
    fn from(p: Persetujuan) -> Self {
        Self {
            versi: p.versi,
            disetujui_pada: p.disetujui_pada,
        }
    }
}
