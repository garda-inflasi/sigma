use chrono::{DateTime, Utc};
use kernel::{RepoError, ValidationError};
use thiserror::Error;

/// Link in an e-mail that works once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tautan {
    ResetSandi,
    Undangan,
}

impl std::fmt::Display for Tautan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::ResetSandi => "Tautan atur ulang tidak valid atau sudah dipakai. Minta tautan baru.",
            Self::Undangan => {
                "Tautan undangan tidak valid atau sudah dipakai. Minta administrator mengirim undangan baru."
            }
        })
    }
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GalatGoogle {
    #[error("SSO Google belum diaktifkan")]
    Nonaktif,
    /// The identity Google sent does not hold up; the text may be shown.
    #[error("{0}")]
    Ditolak(String),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GalatPasskey {
    #[error("passkey belum dikonfigurasi")]
    Nonaktif,
    /// For the log only.
    #[error("{0}")]
    Ditolak(String),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum IdentitasError {
    #[error("{}", .0.violation)]
    Validasi(#[from] ValidationError),
    #[error("{0}")]
    SandiLemah(String),
    /// The same for an unknown address, a wrong password and an inactive account.
    #[error("email atau kata sandi salah")]
    KredensialSalah,
    #[error("Akun terkunci karena terlalu banyak percobaan gagal. Coba lagi nanti.")]
    AkunTerkunci { sampai: DateTime<Utc> },
    #[error("terlalu banyak percobaan, coba lagi nanti")]
    TerlaluSering { sampai: DateTime<Utc> },
    #[error("sesi verifikasi berakhir, silakan masuk ulang")]
    TantanganBerakhir,
    #[error("kode OTP atau kode cadangan tidak valid")]
    KodeMfaSalah,
    #[error("{0}")]
    SesiBerakhir(&'static str),
    #[error("{0}")]
    TautanTidakBerlaku(Tautan),
    #[error("state SSO tidak valid atau kedaluwarsa")]
    StateGoogleTidakValid,
    #[error("akun Google tidak terdaftar atau nonaktif")]
    GoogleTidakTerdaftar,
    #[error("sesi tidak ditemukan")]
    SesiTidakAda,
    #[error("sesi yang sedang dipakai tidak dapat dicabut dari daftar, gunakan keluar")]
    SesiSedangDipakai,
    /// The token of the caller names no session, so "the others" cannot be told.
    #[error("sesi ini dibuat sebelum pembaruan sistem, masuk ulang lalu coba lagi")]
    SesiTanpaId,
    #[error("pengguna tidak ditemukan")]
    AkunTidakAda,
    #[error("{}", .0.violation)]
    ProfilTidakValid(ValidationError),
    /// The password given again before a sensitive change.
    #[error("konfirmasi kata sandi salah")]
    KonfirmasiSalah,
    #[error("Kata sandi baru harus berbeda dari yang lama")]
    SandiSama,
    #[error("MFA sudah aktif")]
    MfaSudahAktif,
    #[error("MFA belum aktif")]
    MfaBelumAktif,
    #[error("secret MFA belum disiapkan")]
    MfaBelumDisiapkan,
    #[error("Kode verifikasi tidak valid. Periksa kode atau tunggu kode berikutnya.")]
    KodeAktivasiSalah,
    #[error("MFA wajib untuk peran Anda dan tidak dapat dinonaktifkan")]
    MfaDiwajibkan,
    #[error("masuk dengan sidik jari belum diaktifkan")]
    PasskeyNonaktif,
    /// The same for a device that is not enrolled, an inactive account and a wrong signature.
    #[error(
        "Sidik jari perangkat ini tidak dikenali. Masuk dengan kata sandi, lalu daftarkan perangkat ini di Profil."
    )]
    PasskeyDitolak,
    #[error("Pendaftaran sidik jari tidak berhasil atau waktunya habis. Ulangi dari awal.")]
    PasskeyGagalDaftar,
    #[error("perangkat tidak ditemukan")]
    PasskeyTidakAda,
    #[error("Jumlah perangkat sudah maksimal. Hapus salah satu lebih dulu.")]
    PasskeyPenuh,
    #[error(transparent)]
    Google(GalatGoogle),
    #[error(transparent)]
    Repo(#[from] RepoError),
}

impl From<GalatGoogle> for IdentitasError {
    fn from(e: GalatGoogle) -> Self {
        match e {
            GalatGoogle::Repo(e) => Self::Repo(e),
            e => Self::Google(e),
        }
    }
}
