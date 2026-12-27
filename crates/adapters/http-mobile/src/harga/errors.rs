use harga::application::HargaError;
use harga::application::ports::inbound::EntriTersimpan;
use harga::domain::bentrok::RincianKonflik;
use harga::domain::kiriman::GalatKiriman;
use harga::domain::penyelesaian::Penolakan;
use http_core::{ApiError, ProblemCode};
use serde_json::json;

use super::dto::{KonflikDto, PembandingDto};
use crate::galat::dari_repo;

/// `400` that names the wrong field.
pub(crate) fn wajib(field: &str, pesan: &str) -> ApiError {
    ApiError::new(ProblemCode::ValidationFailed, pesan).dengan_rincian(json!({ "field": field }))
}

pub(crate) fn galat(e: HargaError) -> ApiError {
    let pesan = e.to_string();
    let aturan = |kode: &'static str| ApiError::new(ProblemCode::BusinessRule, pesan).dengan_kode(kode);
    match e {
        HargaError::Kiriman(GalatKiriman::Isian(v)) => wajib(v.field, &v.violation),
        HargaError::Kiriman(GalatKiriman::KoordinatDiLuarAceh) => aturan("KOORDINAT_DI_LUAR_ACEH"),
        HargaError::Kiriman(GalatKiriman::WaktuMasaDepan) => aturan("WAKTU_MASA_DEPAN"),
        HargaError::AcuanTidakAktif => aturan("ACUAN_TIDAK_AKTIF"),
        HargaError::KodeEtikBelum => aturan("KODE_ETIK_BELUM"),
        HargaError::TugasTidakCocok => aturan("TUGAS_TIDAK_COCOK"),
        HargaError::KunciDipakaiUlang => aturan("KUNCI_DIPAKAI_ULANG"),
        HargaError::EntriTidakDitemukan => ApiError::new(ProblemCode::NotFound, e.to_string()),
        HargaError::Ditolak(p) => ditolak(p),
        HargaError::Repo(e) => dari_repo(&e),
    }
}

fn ditolak(p: Penolakan) -> ApiError {
    let tolak =
        |kode: &'static str, pesan: &str| ApiError::new(ProblemCode::Conflict, pesan).dengan_kode(kode);
    match p {
        Penolakan::Terkunci(status) => tolak(
            "ENTRI_TERKUNCI",
            "entri sudah diputuskan validator, jadi tidak bisa diubah",
        )
        .dengan_rincian(json!({ "status": status.nama() })),
        Penolakan::VersiBerubah { versi, status } => {
            tolak("VERSI_BERUBAH", "entri sudah berubah sejak terakhir dilihat")
                .dengan_rincian(json!({ "versi": versi, "status": status.nama() }))
        }
        Penolakan::BukanKonflik(status) => tolak("BUKAN_KONFLIK", "konflik entri ini sudah selesai")
            .dengan_rincian(json!({ "status": status.nama() })),
    }
}

pub(crate) fn konflik(entri: &EntriTersimpan, r: &RincianKonflik) -> ApiError {
    let rincian = KonflikDto {
        harga_id: entri.id,
        versi: entri.versi,
        pembanding: PembandingDto {
            harga: r.harga,
            dicatat_pada: r.dicatat_pada,
        },
        median_7_hari: r.median_7_hari,
        selisih_persen: r.selisih_persen,
    };
    ApiError::new(
        ProblemCode::Conflict,
        "Petugas lain mencatat harga berbeda. Harga Anda tersimpan dan perlu dicek.",
    )
    .dengan_kode("HARGA_KONFLIK")
    .dengan_rincian(json!(rincian))
}
