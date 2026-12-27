// Dihasilkan dari openapi/mobile.json oleh `cargo run -p kontrak`. Jangan diubah dengan tangan.

use crate::domain::galat::Aksi;

/// Layar yang diminta kontrak saat sebuah galat terjadi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layar {
    Aktifkan2fa,
    GantiSandi,
    KodeEtik,
    Masuk,
    PerbaruiAplikasi,
    SelesaikanKonflik,
}

impl Layar {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Aktifkan2fa => "aktifkan-2fa",
            Self::GantiSandi => "ganti-sandi",
            Self::KodeEtik => "kode-etik",
            Self::Masuk => "masuk",
            Self::PerbaruiAplikasi => "perbarui-aplikasi",
            Self::SelesaikanKonflik => "selesaikan-konflik",
        }
    }
}

/// Kode, tindakan, dan teks yang ditampilkan.
pub(crate) const KODE_GALAT: &[(&str, Aksi, &str)] = &[
    ("VALIDASI_GAGAL", Aksi::Tampilkan, "Isian belum benar. Periksa lagi."),
    ("HEADER_WAJIB", Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("TOKEN_TIDAK_VALID", Aksi::Refresh, "Sesi berakhir. Silakan masuk lagi."),
    ("IZIN_BERUBAH", Aksi::Refresh, "Hak akses Anda berubah."),
    ("KREDENSIAL_SALAH", Aksi::Tampilkan, "Email atau kata sandi salah."),
    ("MFA_KEDALUWARSA", Aksi::BukaLayar(Layar::Masuk), "Waktu verifikasi habis. Masuk lagi."),
    ("GOOGLE_DITOLAK", Aksi::Tampilkan, "Masuk dengan Google gagal. Coba lagi atau pakai kata sandi."),
    ("TIDAK_BERIZIN", Aksi::Tampilkan, "Akun Anda tidak punya akses ke fitur ini."),
    ("WAJIB_GANTI_PASSWORD", Aksi::BukaLayar(Layar::GantiSandi), "Ganti kata sandi dulu untuk melanjutkan."),
    ("WAJIB_SETUP_MFA", Aksi::BukaLayar(Layar::Aktifkan2fa), "Aktifkan verifikasi 2 langkah dulu untuk melanjutkan."),
    ("AKUN_TIDAK_TERDAFTAR", Aksi::Tampilkan, "Akun Google ini belum terdaftar. Hubungi koordinator."),
    ("TIDAK_DITEMUKAN", Aksi::Tampilkan, "Data tidak ditemukan atau sudah dihapus."),
    ("METODE_TIDAK_DIDUKUNG", Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("KONFLIK", Aksi::Tampilkan, "Data sudah berubah. Muat ulang lalu coba lagi."),
    ("HARGA_KONFLIK", Aksi::BukaLayar(Layar::SelesaikanKonflik), "Harga Anda tersimpan, tetapi berbeda dari petugas lain. Periksa lagi."),
    ("VERSI_BERUBAH", Aksi::Tampilkan, "Harga ini sudah berubah. Lihat versi terbaru."),
    ("BUKAN_KONFLIK", Aksi::Tampilkan, "Konflik ini sudah selesai."),
    ("KUNCI_DIPAKAI_ULANG", Aksi::Tampilkan, "Kiriman ini bentrok dengan kiriman lain. Catat ulang harganya."),
    ("ENTRI_TERKUNCI", Aksi::Tampilkan, "Harga sudah divalidasi, jadi tidak bisa diubah."),
    ("MFA_SUDAH_AKTIF", Aksi::Tampilkan, "Verifikasi 2 langkah sudah aktif."),
    ("SESI_SEDANG_DIPAKAI", Aksi::Tampilkan, "Ini HP yang sedang dipakai. Gunakan tombol Keluar."),
    ("SSO_NONAKTIF", Aksi::Tampilkan, "Masuk dengan Google belum tersedia. Pakai kata sandi."),
    ("BODY_TERLALU_BESAR", Aksi::Tampilkan, "Data yang dikirim terlalu besar."),
    ("FOTO_TERLALU_BESAR", Aksi::Tampilkan, "Ukuran foto melebihi 5 MB. Ambil ulang fotonya."),
    ("FORMAT_TIDAK_DIDUKUNG", Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    ("FOTO_FORMAT", Aksi::Tampilkan, "Foto harus JPEG, PNG, atau WebP."),
    ("ATURAN_TIDAK_TERPENUHI", Aksi::Tampilkan, "Permintaan tidak bisa diproses."),
    ("ACUAN_TIDAK_AKTIF", Aksi::Tampilkan, "Pasar atau komoditas ini sudah tidak dipakai. Muat ulang data acuan."),
    ("FOTO_RUSAK", Aksi::Tampilkan, "Foto tidak bisa dibaca. Ambil ulang fotonya."),
    ("KODE_ETIK_BELUM", Aksi::BukaLayar(Layar::KodeEtik), "Setujui kode etik dulu. Harga dikirim setelahnya."),
    ("KODE_ETIK_VERSI_LAMA", Aksi::BukaLayar(Layar::KodeEtik), "Kode etik sudah diperbarui. Baca versi terbaru."),
    ("KOORDINAT_DI_LUAR_ACEH", Aksi::Tampilkan, "Lokasi berada di luar Aceh. Periksa GPS."),
    ("MFA_BELUM_AKTIF", Aksi::Tampilkan, "Verifikasi 2 langkah belum aktif."),
    ("MFA_BELUM_DISIAPKAN", Aksi::BukaLayar(Layar::Aktifkan2fa), "Mulai lagi pengaturan verifikasi 2 langkah."),
    ("MFA_DIWAJIBKAN", Aksi::Tampilkan, "Verifikasi 2 langkah wajib untuk peran Anda."),
    ("MFA_KODE_SALAH", Aksi::Tampilkan, "Kode salah. Coba kode terbaru."),
    ("NAMA_TIDAK_VALID", Aksi::Tampilkan, "Nama belum benar."),
    ("TELEPON_TIDAK_VALID", Aksi::Tampilkan, "Nomor telepon belum benar."),
    ("PASSWORD_LAMA_SALAH", Aksi::Tampilkan, "Kata sandi lama salah."),
    ("PASSWORD_LEMAH", Aksi::Tampilkan, "Kata sandi terlalu lemah."),
    ("PASSWORD_SALAH", Aksi::Tampilkan, "Kata sandi salah."),
    ("PASSWORD_SAMA", Aksi::Tampilkan, "Kata sandi baru harus berbeda dari yang lama."),
    ("TAUTAN_TIDAK_BERLAKU", Aksi::BukaLayar(Layar::Masuk), "Tautan sudah dipakai atau kedaluwarsa. Minta tautan baru."),
    ("TIPE_BELUM_DIDUKUNG", Aksi::Tampilkan, "Harga grosir belum bisa dicatat."),
    ("TUGAS_TIDAK_COCOK", Aksi::Tampilkan, "Harga ini tidak cocok dengan tugasnya. Muat ulang tugas."),
    ("WAKTU_MASA_DEPAN", Aksi::Tampilkan, "Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP."),
    ("AKUN_TERKUNCI", Aksi::Tampilkan, "Akun terkunci sementara karena terlalu banyak percobaan."),
    ("VERSI_KEDALUWARSA", Aksi::BukaLayar(Layar::PerbaruiAplikasi), "Aplikasi perlu diperbarui."),
    ("TERLALU_BANYAK_PERMINTAAN", Aksi::Ulangi, "Terlalu banyak permintaan. Tunggu sebentar."),
    ("KESALAHAN_SERVER", Aksi::Ulangi, "Terjadi kesalahan di server. Coba lagi nanti."),
    ("LAYANAN_TIDAK_TERSEDIA", Aksi::Ulangi, "Layanan sedang tidak tersedia. Dicoba lagi otomatis."),
    ("WAKTU_HABIS", Aksi::Ulangi, "Server terlalu lama menjawab. Dicoba lagi otomatis."),
];
