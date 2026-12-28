//! What happened on an account: sessions, sign-in events and the sentences for its owner.

use chrono::{DateTime, Utc};
use uuid::Uuid;

use super::sesi::Klien;

/// Device of a session as its owner recognises it. The web only has the user agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PerangkatSesi {
    pub nama: Option<String>,
    pub platform: Option<String>,
    pub versi_app: Option<String>,
    pub user_agent: Option<String>,
    pub kota: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SesiAktif {
    pub id: Uuid,
    pub klien: Klien,
    pub perangkat: PerangkatSesi,
    pub ip: Option<String>,
    pub mulai: DateTime<Utc>,
    pub terakhir_dipakai: DateTime<Utc>,
    pub kedaluwarsa: DateTime<Utc>,
    /// The first sign-in from this city in 90 days. Never true without a city.
    pub is_lokasi_baru: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JenisKejadian {
    Masuk,
    Gagal,
    Keluar,
    Refresh,
}

impl JenisKejadian {
    pub const SEMUA: [Self; 4] = [Self::Masuk, Self::Gagal, Self::Keluar, Self::Refresh];

    pub fn nama(self) -> &'static str {
        match self {
            Self::Masuk => "MASUK",
            Self::Gagal => "GAGAL",
            Self::Keluar => "KELUAR",
            Self::Refresh => "REFRESH",
        }
    }

    pub fn parse(nama: &str) -> Option<Self> {
        Self::SEMUA.into_iter().find(|j| j.nama() == nama)
    }
}

/// One line of the sign-in history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kejadian {
    pub waktu: DateTime<Utc>,
    /// Orders events of the same moment, together with `waktu`.
    pub urut: String,
    pub jenis: JenisKejadian,
    /// `SANDI`, `GOOGLE` or `PASSKEY`, for sign-ins where it is known.
    pub metode: Option<String>,
    pub perangkat: PerangkatSesi,
    /// Address of a failed attempt, whose city was not looked up when it happened.
    pub ip: Option<String>,
}

/// One audited action by the account, or by someone else on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aktivitas {
    pub id: i64,
    pub waktu: DateTime<Utc>,
    pub aksi: String,
    pub hasil: String,
    pub is_pelaku: bool,
}

fn kalimat(aksi: &str, is_pelaku: bool) -> &'static str {
    match (aksi, is_pelaku) {
        ("LOGIN", _) => "Masuk ke akun",
        ("SSO_LOGIN", _) => "Masuk dengan Google",
        ("SSO_LINK", _) => "Menautkan akun Google",
        ("LOGOUT", _) => "Keluar dari akun",
        ("LOGOUT_ALL", _) => "Keluar dari semua perangkat",
        ("REVOKE_SESSION", _) => "Mengeluarkan satu perangkat",
        ("REVOKE_OTHER_SESSIONS", _) => "Mengeluarkan semua perangkat lain",
        ("TOKEN_REUSE", _) => "Sesi diakhiri karena token lama dipakai ulang",
        ("AKTIVASI_AKUN", _) => "Mengaktifkan akun",
        ("CHANGE_PASSWORD" | "GANTI_PASSWORD", _) => "Mengganti kata sandi",
        ("FORGOT_PASSWORD", _) => "Meminta tautan atur ulang kata sandi",
        ("RESET_PASSWORD", _) => "Mengatur ulang kata sandi lewat email",
        ("UPDATE_PROFIL", _) => "Memperbarui profil",
        ("MFA_SETUP", _) => "Menyiapkan verifikasi 2 langkah",
        ("MFA_VERIFY" | "AKTIFKAN_MFA", _) => "Mengaktifkan verifikasi 2 langkah atau membuat kode cadangan",
        ("MFA_DISABLE", _) => "Menonaktifkan verifikasi 2 langkah",
        ("PASSKEY_DAFTAR", _) => "Mendaftarkan sidik jari di satu perangkat",
        ("PASSKEY_HAPUS", _) => "Menghapus sidik jari satu perangkat",
        ("HARGA_INPUT", _) => "Mengirim entri harga",
        ("HARGA_UBAH", _) => "Mengubah entri harga",
        ("HARGA_CATATAN", _) => "Menambahkan catatan pada entri harga",
        ("UPLOAD_FOTO_HARGA", _) => "Mengunggah foto harga",
        ("TUGAS_TANDAI_SELESAI", _) => "Menyelesaikan tugas",
        ("SETUJUI_KODE_ETIK", _) => "Menyetujui kode etik",
        ("PUSH_DAFTAR", _) => "Mengaktifkan notifikasi di satu HP",
        ("PUSH_HAPUS", _) => "Mematikan notifikasi di satu HP",
        ("RESET_PASSWORD_ADMIN", false) => "Kata sandi Anda diatur ulang oleh admin",
        ("RESET_MFA", false) => "Verifikasi 2 langkah Anda diatur ulang oleh admin",
        ("FORCE_LOGOUT", false) => "Anda dikeluarkan dari semua perangkat oleh admin",
        ("UNLOCK_USER", false) => "Kunci akun Anda dibuka oleh admin",
        ("UPDATE_USER", false) => "Data akun Anda diubah oleh admin",
        ("CREATE_USER" | "BUAT_PENGGUNA", false) => "Akun Anda dibuat oleh admin",
        ("UNDANG_PENGGUNA", false) => "Anda diundang oleh admin",
        ("ASSIGN_ROLE", false) => "Peran Anda diubah oleh admin",
        ("GRANT_USER_PERMISSION" | "BERI_IZIN_LANGSUNG", false) => "Anda diberi izin tambahan oleh admin",
        ("REVOKE_USER_PERMISSION" | "CABUT_IZIN_LANGSUNG", false) => "Izin tambahan Anda dicabut oleh admin",
        (_, true) => "Aktivitas lain di akun ini",
        (_, false) => "Perubahan lain pada akun Anda oleh admin",
    }
}

impl Aktivitas {
    /// The action as a sentence. An unknown code is never shown.
    pub fn ringkasan(&self) -> String {
        let teks = kalimat(&self.aksi, self.is_pelaku);
        match self.hasil.as_str() {
            "GAGAL" => format!("{teks} (gagal)"),
            "DITOLAK" => format!("{teks} (ditolak)"),
            _ => teks.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_summary_never_shows_a_code() {
        let ringkas = |aksi: &str, hasil: &str, is_pelaku| {
            Aktivitas {
                id: 1,
                waktu: DateTime::UNIX_EPOCH,
                aksi: aksi.into(),
                hasil: hasil.into(),
                is_pelaku,
            }
            .ringkasan()
        };
        assert_eq!(ringkas("LOGIN", "GAGAL", true), "Masuk ke akun (gagal)");
        assert_eq!(
            ringkas("ASSIGN_ROLE", "BERHASIL", false),
            "Peran Anda diubah oleh admin"
        );
        for is_pelaku in [true, false] {
            assert!(!ringkas("AKSI_BARU", "BERHASIL", is_pelaku).contains('_'));
        }
        for j in JenisKejadian::SEMUA {
            assert_eq!(JenisKejadian::parse(j.nama()), Some(j));
        }
    }
}
