use http_core::{ApiError, ProblemCode};
use lapangan::application::LapanganError;
use serde_json::json;

use crate::galat::dari_repo;
use crate::harga::wajib;

pub(crate) fn galat(e: LapanganError) -> ApiError {
    match e {
        LapanganError::Validasi(v) => wajib(v.field, &v.violation),
        LapanganError::TugasTidakDitemukan => ApiError::new(ProblemCode::NotFound, e.to_string()),
        LapanganError::DiLuarCakupan(_) => ApiError::new(ProblemCode::Forbidden, e.to_string()),
        LapanganError::TugasTerkunci(_) => ApiError::new(ProblemCode::Conflict, e.to_string()),
        LapanganError::EntriTidakDitemukan
        | LapanganError::FotoTidakAda
        | LapanganError::BerkasFotoTidakAda => ApiError::new(ProblemCode::NotFound, e.to_string()),
        LapanganError::EntriTerkunci => {
            ApiError::new(ProblemCode::Conflict, e.to_string()).dengan_kode("ENTRI_TERKUNCI")
        }
        LapanganError::FotoTerlaluBesar => {
            ApiError::new(ProblemCode::PayloadTooLarge, e.to_string()).dengan_kode("FOTO_TERLALU_BESAR")
        }
        LapanganError::FotoFormat(_) => ApiError::new(
            ProblemCode::UnsupportedMediaType,
            "foto harus JPEG, PNG, atau WebP",
        )
        .dengan_kode("FOTO_FORMAT"),
        LapanganError::FotoRusak => {
            ApiError::new(ProblemCode::BusinessRule, e.to_string()).dengan_kode("FOTO_RUSAK")
        }
        LapanganError::KodeEtikTidakAda => ApiError::new(ProblemCode::NotFound, e.to_string()),
        LapanganError::KodeEtikVersiLama { ref versi_aktif } => {
            ApiError::new(ProblemCode::BusinessRule, e.to_string())
                .dengan_kode("KODE_ETIK_VERSI_LAMA")
                .dengan_rincian(json!({ "versi_aktif": versi_aktif }))
        }
        LapanganError::Repo(e) => dari_repo(&e),
    }
}
