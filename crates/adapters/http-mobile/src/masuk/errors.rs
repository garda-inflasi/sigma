use http_core::{ApiError, ProblemCode, sisa_detik};
use identity::application::{GalatGoogle, IdentitasError};
use serde_json::json;

use crate::galat::dari_repo;
use crate::harga::wajib;

/// 422 with a code of its own.
fn aturan(kode: &'static str, e: &IdentitasError) -> ApiError {
    ApiError::new(ProblemCode::BusinessRule, e.to_string()).dengan_kode(kode)
}

pub(crate) fn galat(e: IdentitasError) -> ApiError {
    use IdentitasError as E;
    let polos = |jenis| ApiError::new(jenis, e.to_string());
    match &e {
        E::Validasi(v) => wajib(v.field, &v.violation),
        E::SandiLemah(_) => aturan("PASSWORD_LEMAH", &e),
        E::KredensialSalah => polos(ProblemCode::InvalidCredentials),
        E::AkunTerkunci { sampai } => {
            let sisa = sisa_detik(*sampai);
            ApiError {
                retry_after_secs: Some(sisa),
                ..polos(ProblemCode::AccountLocked)
            }
            .dengan_rincian(json!({ "terkunci_sampai": sampai, "sisa_detik": sisa }))
        }
        E::TerlaluSering { sampai } => ApiError::rate_limited(sisa_detik(*sampai)),
        E::TantanganBerakhir => polos(ProblemCode::MfaChallengeExpired),
        E::KodeMfaSalah => polos(ProblemCode::MfaCodeInvalid),
        E::SesiBerakhir(_) => polos(ProblemCode::Unauthorized),
        E::TautanTidakBerlaku(_) => aturan("TAUTAN_TIDAK_BERLAKU", &e),
        E::StateGoogleTidakValid | E::Google(GalatGoogle::Ditolak(_)) => {
            polos(ProblemCode::Unauthorized).dengan_kode("GOOGLE_DITOLAK")
        }
        // Passkeys belong to the web; no use case of this API returns these.
        E::PasskeyDitolak => polos(ProblemCode::Unauthorized),
        E::PasskeyGagalDaftar => polos(ProblemCode::BusinessRule),
        E::PasskeyNonaktif | E::PasskeyPenuh => polos(ProblemCode::Conflict),
        E::PasskeyTidakAda => polos(ProblemCode::NotFound),
        E::GoogleTidakTerdaftar => polos(ProblemCode::Forbidden).dengan_kode("AKUN_TIDAK_TERDAFTAR"),
        E::ProfilTidakValid(v) if v.field == "telepon" => aturan("TELEPON_TIDAK_VALID", &e),
        E::ProfilTidakValid(_) => aturan("NAMA_TIDAK_VALID", &e),
        // Never 401: the application would refresh its token and send the wrong password again.
        E::KonfirmasiSalah => aturan("PASSWORD_SALAH", &e),
        E::SandiSama => aturan("PASSWORD_SAMA", &e),
        E::MfaSudahAktif => polos(ProblemCode::Conflict).dengan_kode("MFA_SUDAH_AKTIF"),
        E::MfaBelumAktif => aturan("MFA_BELUM_AKTIF", &e),
        E::MfaBelumDisiapkan => aturan("MFA_BELUM_DISIAPKAN", &e),
        E::KodeAktivasiSalah => aturan("MFA_KODE_SALAH", &e),
        E::MfaDiwajibkan => aturan("MFA_DIWAJIBKAN", &e),
        E::SesiSedangDipakai => polos(ProblemCode::Conflict).dengan_kode("SESI_SEDANG_DIPAKAI"),
        E::SesiTanpaId => polos(ProblemCode::Conflict),
        E::AkunTidakAda | E::SesiTidakAda => polos(ProblemCode::NotFound),
        E::Google(GalatGoogle::Nonaktif) => polos(ProblemCode::Conflict).dengan_kode("SSO_NONAKTIF"),
        E::Repo(e) | E::Google(GalatGoogle::Repo(e)) => {
            tracing::error!(error = %e, "layanan masuk gagal");
            dari_repo(e)
        }
    }
}
