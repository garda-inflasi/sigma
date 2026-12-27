use identity::application::ports::inbound::{AwalGoogle, HasilMasuk, SesiDiperbarui, SesiTerbit};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// Print only the name of a type that carries passwords, codes or tokens, so that none can reach a log.
macro_rules! debug_tertutup {
    ($($t:ident),+ $(,)?) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )+};
}

pub(crate) use debug_tertutup;

debug_tertutup!(
    MasukReq,
    MfaReq,
    GoogleReq,
    AktivasiReq,
    LupaSandiReq,
    ResetSandiReq,
    RefreshReq,
    KeluarReq,
    SesiDto,
    TokenDto,
    AwalGoogleDto,
);

#[derive(Deserialize, ToSchema)]
pub struct MasukReq {
    pub email: String,
    #[schema(format = Password)]
    pub password: String,
    /// Nama HP untuk daftar perangkat, mis. `Galaxy A54`.
    pub device: Option<String>,
}

/// Tepat satu dari `code` dan `backup_code`.
#[derive(Deserialize, ToSchema)]
pub struct MfaReq {
    pub mfa_token: String,
    /// 6 digit dari aplikasi autentikator.
    pub code: Option<String>,
    /// Kode cadangan; hanya berlaku sekali.
    pub backup_code: Option<String>,
    pub device: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct GoogleReq {
    pub state: String,
    pub id_token: String,
    pub device: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct AktivasiReq {
    /// Isi `token` pada tautan undangan.
    pub kode_undangan: String,
    #[schema(format = Password)]
    pub password: String,
    pub device: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct LupaSandiReq {
    pub email: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ResetSandiReq {
    /// Isi `token` pada tautan email.
    pub token: String,
    #[schema(format = Password)]
    pub password: String,
}

#[derive(Deserialize, ToSchema)]
pub struct RefreshReq {
    pub refresh_token: String,
}

#[derive(Default, Deserialize, ToSchema)]
pub struct KeluarReq {
    /// Bukti sesi bila access token sudah kedaluwarsa.
    pub refresh_token: Option<String>,
}

/// Dua bentuk: sesi (`access_token` dan `refresh_token` ada), atau `mfa_required: true` dengan `mfa_token` dan tanpa
/// token sesi.
#[derive(Serialize, ToSchema)]
pub struct SesiDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Umur `access_token`, atau `mfa_token` saat 2FA diperlukan, dalam detik.
    #[schema(example = 900)]
    pub expires_in: i64,
    pub mfa_required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mfa_token: Option<String>,
    /// Benar: rute selain `change-password` dijawab 403 `WAJIB_GANTI_PASSWORD`.
    pub wajib_ganti_password: bool,
    /// Benar: rute selain `mfa/setup` dan `mfa/verify` dijawab 403 `WAJIB_SETUP_MFA`.
    pub wajib_setup_mfa: bool,
}

impl From<SesiTerbit> for SesiDto {
    fn from(s: SesiTerbit) -> Self {
        Self {
            access_token: Some(s.akses.expose().into()),
            refresh_token: Some(s.refresh.expose().into()),
            expires_in: s.berlaku_detik,
            mfa_required: false,
            mfa_token: None,
            wajib_ganti_password: s.akun.wajib_ganti_password,
            wajib_setup_mfa: s.akun.wajib_setup_mfa(),
        }
    }
}

impl From<HasilMasuk> for SesiDto {
    fn from(h: HasilMasuk) -> Self {
        match h {
            HasilMasuk::Sesi(s) => (*s).into(),
            HasilMasuk::PerluMfa {
                tantangan,
                berlaku_detik,
            } => Self {
                access_token: None,
                refresh_token: None,
                expires_in: berlaku_detik,
                mfa_required: true,
                mfa_token: Some(tantangan.expose().into()),
                wajib_ganti_password: false,
                wajib_setup_mfa: false,
            },
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct TokenDto {
    pub access_token: String,
    /// Tidak ada bila refresh lain yang bersamaan sudah menerima penggantinya; tetap pakai yang terbaru di penyimpanan.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[schema(example = 900)]
    pub expires_in: i64,
    pub wajib_ganti_password: bool,
    pub wajib_setup_mfa: bool,
}

impl From<SesiDiperbarui> for TokenDto {
    fn from(s: SesiDiperbarui) -> Self {
        Self {
            access_token: s.akses.expose().into(),
            refresh_token: s.refresh.map(|t| t.expose().into()),
            expires_in: s.berlaku_detik,
            wajib_ganti_password: s.wajib_ganti_password,
            wajib_setup_mfa: s.wajib_setup_mfa,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SsoDto {
    /// Benar bila tombol Google boleh ditampilkan.
    pub google: bool,
}

#[derive(Serialize, ToSchema)]
pub struct AwalGoogleDto {
    /// Kirim kembali bersama `id_token`.
    pub state: String,
    /// Berikan ke SDK Google sebagai `nonce`; berlaku 10 menit dan sekali pakai.
    pub nonce: String,
}

impl From<AwalGoogle> for AwalGoogleDto {
    fn from(a: AwalGoogle) -> Self {
        Self {
            state: a.state,
            nonce: a.nonce,
        }
    }
}
