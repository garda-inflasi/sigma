use chrono::{DateTime, Utc};
use lapangan::application::ports::inbound::KinerjaTerbaca;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct KinerjaQuery {
    /// Bulan (WIB), `YYYY-MM`. Bawaan bulan berjalan; bulan yang belum mulai ditolak 400.
    #[param(example = "2026-12")]
    pub periode: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KinerjaDto {
    #[schema(example = "2026-12")]
    pub periode: String,
    /// Harga yang dicatat di bulan itu, semua status.
    pub entri_terkirim: i64,
    /// Tugas selesai dari semua tugas yang tenggatnya di bulan itu.
    #[schema(example = 85.7)]
    pub persen_tugas_selesai: Option<f64>,
    /// Tugas yang selesai paling lambat pada tenggatnya, dari tugas selesai.
    #[schema(example = 91.7)]
    pub persen_tepat_waktu: Option<f64>,
    /// Harga yang divalidasi atau dipublikasi, dari yang sudah diputuskan. Yang belum diperiksa tidak dihitung.
    #[schema(example = 97.1)]
    pub persen_lolos_validasi: Option<f64>,
    pub diperbarui_pada: DateTime<Utc>,
}

impl From<KinerjaTerbaca> for KinerjaDto {
    fn from(k: KinerjaTerbaca) -> Self {
        Self {
            periode: k.periode.to_string(),
            entri_terkirim: k.kinerja.entri_terkirim,
            persen_tugas_selesai: k.kinerja.persen_tugas_selesai,
            persen_tepat_waktu: k.kinerja.persen_tepat_waktu,
            persen_lolos_validasi: k.kinerja.persen_lolos_validasi,
            diperbarui_pada: k.dihitung_pada,
        }
    }
}
