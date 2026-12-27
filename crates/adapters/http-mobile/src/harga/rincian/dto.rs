use chrono::{DateTime, Utc};
use harga::application::ports::inbound::{DetailEntri, LangkahHarga};
use harga::application::ports::outbound::{AsalEntri, VersiEntri};
use harga::domain::kiriman::SumberLokasi;
use harga::domain::status::TugasId;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::harga::dto::{EntriSayaDto, PembandingDto};

#[derive(Debug, Serialize, ToSchema)]
pub struct DetailDto {
    #[serde(flatten)]
    pub entri: EntriSayaDto,
    #[schema(example = "kg")]
    pub satuan: String,
    pub akurasi_m: Option<f64>,
    /// `gps`, `jaringan`, atau `simulasi`.
    pub sumber_lokasi: Option<&'static str>,
    /// Jarak ke titik pasar; `null` tanpa lokasi.
    pub jarak_m: Option<i64>,
    pub catatan: Option<String>,
    /// Path foto ukuran penuh, dibuka dengan token; `null` bila belum ada foto.
    pub foto_url: Option<String>,
    /// Harga petugas lain; hanya untuk entri `KONFLIK`.
    pub pembanding: Option<PembandingDto>,
}

impl From<DetailEntri> for DetailDto {
    fn from(d: DetailEntri) -> Self {
        let r = d.rincian;
        Self {
            foto_url: r.entri.ada_foto.then(|| crate::foto::url(r.entri.id)),
            entri: r.entri.into(),
            satuan: r.satuan,
            akurasi_m: r.akurasi_m,
            sumber_lokasi: r.sumber_lokasi.map(|s| match s {
                SumberLokasi::Gps => "gps",
                SumberLokasi::Jaringan => "jaringan",
                SumberLokasi::Simulasi => "simulasi",
            }),
            jarak_m: r.jarak_m,
            catatan: r.catatan,
            pembanding: d.pembanding.map(|p| PembandingDto {
                harga: p.harga,
                dicatat_pada: p.dicatat_pada,
            }),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LangkahDto {
    #[schema(example = "DIVALIDASI")]
    pub status: &'static str,
    pub waktu: DateTime<Utc>,
    #[schema(example = "Validator")]
    pub oleh: String,
    pub alasan: Option<String>,
}

impl From<LangkahHarga> for LangkahDto {
    fn from(l: LangkahHarga) -> Self {
        Self {
            status: l.status.nama(),
            waktu: l.waktu,
            oleh: l.oleh,
            alasan: l.alasan,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct VersiDto {
    pub versi: i32,
    pub harga: i32,
    #[schema(example = "DIAJUKAN")]
    pub status: &'static str,
    /// `INPUT`, `UBAH`, `AJUKAN`, `KEMBALIKAN`, `VALIDASI`, `PUBLIKASI`, `TOLAK`, atau `MIGRASI`.
    #[schema(example = "INPUT")]
    pub aksi: String,
    pub diubah_pada: DateTime<Utc>,
}

impl From<VersiEntri> for VersiDto {
    fn from(v: VersiEntri) -> Self {
        Self {
            versi: v.versi,
            harga: v.harga,
            status: v.status.nama(),
            aksi: v.aksi,
            diubah_pada: v.diubah_pada,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AsalDto {
    pub local_id: Option<String>,
    /// Sama dengan `local_id` untuk entri dari aplikasi ini.
    pub idempotency_key: Option<String>,
    /// `X-Device-Id` saat dikirim.
    pub perangkat: Option<Uuid>,
    pub versi_app: Option<String>,
    pub dicatat_pada: DateTime<Utc>,
    pub diterima_pada: DateTime<Utc>,
    #[schema(value_type = Option<String>, example = "77")]
    pub tugas_id: Option<TugasId>,
}

impl From<AsalEntri> for AsalDto {
    fn from(a: AsalEntri) -> Self {
        Self {
            local_id: a.kunci.clone(),
            idempotency_key: a.kunci,
            perangkat: a.perangkat_id,
            versi_app: a.versi_app,
            dicatat_pada: a.dicatat_pada,
            diterima_pada: a.diterima_pada,
            tugas_id: a.tugas_id,
        }
    }
}
