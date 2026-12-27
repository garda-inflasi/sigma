// Generated from openapi/mobile.json by `cargo run -p contract-codegen`. Do not edit.

use crate::domain::error::RecoveryAction;

/// Screens the contract asks for when an error happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppScreen {
    EnableTwoFactor,
    ChangePassword,
    CodeOfConduct,
    SignIn,
    UpdateApp,
    ResolveConflict,
}

impl AppScreen {
    pub fn contract_name(self) -> &'static str {
        match self {
            Self::EnableTwoFactor => "aktifkan-2fa",
            Self::ChangePassword => "ganti-sandi",
            Self::CodeOfConduct => "kode-etik",
            Self::SignIn => "masuk",
            Self::UpdateApp => "perbarui-aplikasi",
            Self::ResolveConflict => "selesaikan-konflik",
        }
    }
}

/// Code, action and the text to show.
pub(crate) const ERROR_CODES: &[(&str, RecoveryAction, &str)] = &[
    ("VALIDASI_GAGAL", RecoveryAction::ShowMessage, "Isian belum benar. Periksa lagi."),
    ("HEADER_WAJIB", RecoveryAction::ShowMessage, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("TOKEN_TIDAK_VALID", RecoveryAction::RefreshSession, "Sesi berakhir. Silakan masuk lagi."),
    ("IZIN_BERUBAH", RecoveryAction::RefreshSession, "Hak akses Anda berubah."),
    ("KREDENSIAL_SALAH", RecoveryAction::ShowMessage, "Email atau kata sandi salah."),
    ("MFA_KEDALUWARSA", RecoveryAction::OpenScreen(AppScreen::SignIn), "Waktu verifikasi habis. Masuk lagi."),
    ("GOOGLE_DITOLAK", RecoveryAction::ShowMessage, "Masuk dengan Google gagal. Coba lagi atau pakai kata sandi."),
    ("TIDAK_BERIZIN", RecoveryAction::ShowMessage, "Akun Anda tidak punya akses ke fitur ini."),
    ("WAJIB_GANTI_PASSWORD", RecoveryAction::OpenScreen(AppScreen::ChangePassword), "Ganti kata sandi dulu untuk melanjutkan."),
    ("WAJIB_SETUP_MFA", RecoveryAction::OpenScreen(AppScreen::EnableTwoFactor), "Aktifkan verifikasi 2 langkah dulu untuk melanjutkan."),
    ("AKUN_TIDAK_TERDAFTAR", RecoveryAction::ShowMessage, "Akun Google ini belum terdaftar. Hubungi koordinator."),
    ("TIDAK_DITEMUKAN", RecoveryAction::ShowMessage, "Data tidak ditemukan atau sudah dihapus."),
    ("METODE_TIDAK_DIDUKUNG", RecoveryAction::ShowMessage, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("KONFLIK", RecoveryAction::ShowMessage, "Data sudah berubah. Muat ulang lalu coba lagi."),
    ("HARGA_KONFLIK", RecoveryAction::OpenScreen(AppScreen::ResolveConflict), "Harga Anda tersimpan, tetapi berbeda dari petugas lain. Periksa lagi."),
    ("VERSI_BERUBAH", RecoveryAction::ShowMessage, "Harga ini sudah berubah. Lihat versi terbaru."),
    ("BUKAN_KONFLIK", RecoveryAction::ShowMessage, "Konflik ini sudah selesai."),
    ("KUNCI_DIPAKAI_ULANG", RecoveryAction::ShowMessage, "Kiriman ini bentrok dengan kiriman lain. Catat ulang harganya."),
    ("ENTRI_TERKUNCI", RecoveryAction::ShowMessage, "Harga sudah divalidasi, jadi tidak bisa diubah."),
    ("MFA_SUDAH_AKTIF", RecoveryAction::ShowMessage, "Verifikasi 2 langkah sudah aktif."),
    ("SESI_SEDANG_DIPAKAI", RecoveryAction::ShowMessage, "Ini HP yang sedang dipakai. Gunakan tombol Keluar."),
    ("SSO_NONAKTIF", RecoveryAction::ShowMessage, "Masuk dengan Google belum tersedia. Pakai kata sandi."),
    ("BODY_TERLALU_BESAR", RecoveryAction::ShowMessage, "Data yang dikirim terlalu besar."),
    ("FOTO_TERLALU_BESAR", RecoveryAction::ShowMessage, "Ukuran foto melebihi 5 MB. Ambil ulang fotonya."),
    ("FORMAT_TIDAK_DIDUKUNG", RecoveryAction::ShowMessage, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("FOTO_FORMAT", RecoveryAction::ShowMessage, "Foto harus JPEG, PNG, atau WebP."),
    ("ATURAN_TIDAK_TERPENUHI", RecoveryAction::ShowMessage, "Permintaan tidak bisa diproses."),
    ("ACUAN_TIDAK_AKTIF", RecoveryAction::ShowMessage, "Pasar atau komoditas ini sudah tidak dipakai. Muat ulang data acuan."),
    ("FOTO_RUSAK", RecoveryAction::ShowMessage, "Foto tidak bisa dibaca. Ambil ulang fotonya."),
    ("KODE_ETIK_BELUM", RecoveryAction::OpenScreen(AppScreen::CodeOfConduct), "Setujui kode etik dulu. Harga dikirim setelahnya."),
    ("KODE_ETIK_VERSI_LAMA", RecoveryAction::OpenScreen(AppScreen::CodeOfConduct), "Kode etik sudah diperbarui. Baca versi terbaru."),
    ("KOORDINAT_DI_LUAR_ACEH", RecoveryAction::ShowMessage, "Lokasi berada di luar Aceh. Periksa GPS."),
    ("MFA_BELUM_AKTIF", RecoveryAction::ShowMessage, "Verifikasi 2 langkah belum aktif."),
    ("MFA_BELUM_DISIAPKAN", RecoveryAction::OpenScreen(AppScreen::EnableTwoFactor), "Mulai lagi pengaturan verifikasi 2 langkah."),
    ("MFA_DIWAJIBKAN", RecoveryAction::ShowMessage, "Verifikasi 2 langkah wajib untuk peran Anda."),
    ("MFA_KODE_SALAH", RecoveryAction::ShowMessage, "Kode salah. Coba kode terbaru."),
    ("NAMA_TIDAK_VALID", RecoveryAction::ShowMessage, "Nama belum benar."),
    ("TELEPON_TIDAK_VALID", RecoveryAction::ShowMessage, "Nomor telepon belum benar."),
    ("PASSWORD_LAMA_SALAH", RecoveryAction::ShowMessage, "Kata sandi lama salah."),
    ("PASSWORD_LEMAH", RecoveryAction::ShowMessage, "Kata sandi terlalu lemah."),
    ("PASSWORD_SALAH", RecoveryAction::ShowMessage, "Kata sandi salah."),
    ("PASSWORD_SAMA", RecoveryAction::ShowMessage, "Kata sandi baru harus berbeda dari yang lama."),
    ("TAUTAN_TIDAK_BERLAKU", RecoveryAction::OpenScreen(AppScreen::SignIn), "Tautan sudah dipakai atau kedaluwarsa. Minta tautan baru."),
    ("TIPE_BELUM_DIDUKUNG", RecoveryAction::ShowMessage, "Harga grosir belum bisa dicatat."),
    ("TUGAS_TIDAK_COCOK", RecoveryAction::ShowMessage, "Harga ini tidak cocok dengan tugasnya. Muat ulang tugas."),
    ("WAKTU_MASA_DEPAN", RecoveryAction::ShowMessage, "Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP."),
    ("AKUN_TERKUNCI", RecoveryAction::ShowMessage, "Akun terkunci sementara karena terlalu banyak percobaan."),
    ("VERSI_KEDALUWARSA", RecoveryAction::OpenScreen(AppScreen::UpdateApp), "Aplikasi perlu diperbarui."),
    ("TERLALU_BANYAK_PERMINTAAN", RecoveryAction::Retry, "Terlalu banyak permintaan. Tunggu sebentar."),
    ("KESALAHAN_SERVER", RecoveryAction::Retry, "Terjadi kesalahan di server. Coba lagi nanti."),
    ("LAYANAN_TIDAK_TERSEDIA", RecoveryAction::Retry, "Layanan sedang tidak tersedia. Dicoba lagi otomatis."),
    ("WAKTU_HABIS", RecoveryAction::Retry, "Server terlalu lama menjawab. Dicoba lagi otomatis."),
];
