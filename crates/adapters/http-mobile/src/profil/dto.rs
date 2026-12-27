use identity::application::ports::inbound::{MfaAktif, ProfilLengkap};
use kernel::SecretString;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::masuk::{SesiDto, debug_tertutup};

debug_tertutup!(
    GantiSandiReq,
    KodeMfaReq,
    SandiReq,
    RahasiaMfaDto,
    MfaAktifDto,
    KodeCadanganDto
);

#[derive(Debug, Serialize, ToSchema)]
pub struct PeranDto {
    #[schema(example = "OPS_MAHASISWA")]
    pub kode: String,
    pub label: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KabupatenDto {
    #[schema(example = "1171")]
    pub kode: String,
    pub nama: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProfilDto {
    pub id: Uuid,
    pub nama: String,
    pub email: String,
    #[schema(example = "+6281234567890")]
    pub telepon: Option<String>,
    pub peran: PeranDto,
    pub kabupaten: Option<KabupatenDto>,
    pub lembaga: Option<String>,
    /// Izin yang ditegakkan server saat ini.
    pub izin: Vec<String>,
    pub mfa_aktif: bool,
    /// Akun ini tidak boleh menonaktifkan 2FA.
    pub mfa_wajib: bool,
    /// `null` selama 2FA tidak aktif.
    pub kode_cadangan_tersisa: Option<i64>,
    pub wajib_ganti_password: bool,
    pub wajib_setup_mfa: bool,
    /// Versi kode etik yang terakhir disetujui.
    pub kode_etik_versi_disetujui: Option<String>,
}

impl From<ProfilLengkap> for ProfilDto {
    fn from(p: ProfilLengkap) -> Self {
        let ProfilLengkap { profil: p, izin } = p;
        let (wajib_setup_mfa, a) = (p.akun.wajib_setup_mfa(), p.akun);
        Self {
            id: a.id,
            nama: a.nama,
            email: a.email,
            telepon: p.telepon,
            peran: PeranDto {
                label: p.peran_label.unwrap_or_else(|| a.peran.clone()),
                kode: a.peran,
            },
            kabupaten: a.kabupaten_kode.map(|kode| KabupatenDto {
                nama: p.kabupaten_nama.unwrap_or_else(|| kode.clone()),
                kode,
            }),
            lembaga: a.lembaga,
            izin,
            mfa_aktif: a.mfa_aktif,
            mfa_wajib: a.mfa_wajib,
            kode_cadangan_tersisa: p.kode_cadangan_tersisa,
            wajib_ganti_password: a.wajib_ganti_password,
            wajib_setup_mfa,
            kode_etik_versi_disetujui: p.kode_etik_versi,
        }
    }
}

/// Field yang tidak dikirim tidak berubah. Field lain, seperti `email` atau `peran`, ditolak 400.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct UbahProfilReq {
    /// 3 sampai 100 karakter.
    pub nama: Option<String>,
    /// Nomor Indonesia, diawali `+62`, `62`, atau `0`. Teks kosong menghapus nomor.
    pub telepon: Option<String>,
}

#[derive(Deserialize, ToSchema)]
pub struct GantiSandiReq {
    #[schema(format = Password)]
    pub password_lama: String,
    #[schema(format = Password)]
    pub password_baru: String,
}

#[derive(Deserialize, ToSchema)]
pub struct KodeMfaReq {
    /// 6 digit dari aplikasi autentikator.
    pub code: String,
}

#[derive(Deserialize, ToSchema)]
pub struct SandiReq {
    #[schema(format = Password)]
    pub password: String,
}

#[derive(Serialize, ToSchema)]
pub struct RahasiaMfaDto {
    pub qr_svg: String,
    /// Base32, untuk diketik bila QR tidak bisa dipindai.
    pub secret: String,
    /// Membuka aplikasi autentikator di HP yang sama.
    pub otpauth_url: String,
}

#[derive(Serialize, ToSchema)]
pub struct KodeCadanganDto {
    /// 10 kode sekali pakai. Hanya ditampilkan sekali ini.
    pub backup_codes: Vec<String>,
}

impl From<Vec<SecretString>> for KodeCadanganDto {
    fn from(kode: Vec<SecretString>) -> Self {
        Self {
            backup_codes: kode.iter().map(|k| k.expose().into()).collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct MfaAktifDto {
    /// 10 kode sekali pakai. Hanya ditampilkan sekali ini.
    pub backup_codes: Vec<String>,
    /// Pengganti token HP ini.
    pub sesi: SesiDto,
}

impl From<MfaAktif> for MfaAktifDto {
    fn from(m: MfaAktif) -> Self {
        Self {
            backup_codes: KodeCadanganDto::from(m.kode_cadangan).backup_codes,
            sesi: m.sesi.into(),
        }
    }
}
