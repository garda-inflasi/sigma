//! Every error code of the contract with the text to show and what the application does. Published in
//! `openapi/mobile.json` under `components.x-kode-galat`; `message` in an answer may be more precise than `teks`.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Aksi {
    /// Show the text; sending the same again gives the same answer.
    Tampilkan,
    /// Send again as it is, later: after `Retry-After`, or with growing pauses.
    Ulangi,
    /// Refresh the token once and send again; sign in when that fails too.
    Refresh,
    /// Open the screen in `layar`.
    BukaLayar,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct KodeGalat {
    pub code: &'static str,
    pub status: &'static [u16],
    pub aksi: Aksi,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layar: Option<&'static str>,
    pub teks: &'static str,
}

const fn k(code: &'static str, status: &'static [u16], aksi: Aksi, teks: &'static str) -> KodeGalat {
    KodeGalat {
        code,
        status,
        aksi,
        layar: None,
        teks,
    }
}

const fn buka(
    code: &'static str,
    status: &'static [u16],
    layar: &'static str,
    teks: &'static str,
) -> KodeGalat {
    KodeGalat {
        code,
        status,
        aksi: Aksi::BukaLayar,
        layar: Some(layar),
        teks,
    }
}

#[rustfmt::skip]
pub const KODE: &[KodeGalat] = &[
    k("VALIDASI_GAGAL", &[400], Aksi::Tampilkan, "Isian belum benar. Periksa lagi."),
    k("HEADER_WAJIB", &[400], Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    k("TOKEN_TIDAK_VALID", &[401], Aksi::Refresh, "Sesi berakhir. Silakan masuk lagi."),
    k("IZIN_BERUBAH", &[401], Aksi::Refresh, "Hak akses Anda berubah."),
    k("KREDENSIAL_SALAH", &[401], Aksi::Tampilkan, "Email atau kata sandi salah."),
    buka("MFA_KEDALUWARSA", &[401], "masuk", "Waktu verifikasi habis. Masuk lagi."),
    k("GOOGLE_DITOLAK", &[401], Aksi::Tampilkan, "Masuk dengan Google gagal. Coba lagi atau pakai kata sandi."),
    k("TIDAK_BERIZIN", &[403], Aksi::Tampilkan, "Akun Anda tidak punya akses ke fitur ini."),
    buka("WAJIB_GANTI_PASSWORD", &[403], "ganti-sandi", "Ganti kata sandi dulu untuk melanjutkan."),
    buka("WAJIB_SETUP_MFA", &[403], "aktifkan-2fa", "Aktifkan verifikasi 2 langkah dulu untuk melanjutkan."),
    k("AKUN_TIDAK_TERDAFTAR", &[403], Aksi::Tampilkan, "Akun Google ini belum terdaftar. Hubungi koordinator."),
    k("TIDAK_DITEMUKAN", &[404], Aksi::Tampilkan, "Data tidak ditemukan atau sudah dihapus."),
    k("METODE_TIDAK_DIDUKUNG", &[405], Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    k("KONFLIK", &[409], Aksi::Tampilkan, "Data sudah berubah. Muat ulang lalu coba lagi."),
    buka("HARGA_KONFLIK", &[409], "selesaikan-konflik", "Harga Anda tersimpan, tetapi berbeda dari petugas lain. Periksa lagi."),
    k("KUNCI_DIPAKAI_ULANG", &[409], Aksi::Tampilkan, "Kiriman ini bentrok dengan kiriman lain. Catat ulang harganya."),
    k("ENTRI_TERKUNCI", &[409], Aksi::Tampilkan, "Harga sudah divalidasi, jadi tidak bisa diubah."),
    k("MFA_SUDAH_AKTIF", &[409], Aksi::Tampilkan, "Verifikasi 2 langkah sudah aktif."),
    k("SESI_SEDANG_DIPAKAI", &[409], Aksi::Tampilkan, "Ini HP yang sedang dipakai. Gunakan tombol Keluar."),
    k("SSO_NONAKTIF", &[409], Aksi::Tampilkan, "Masuk dengan Google belum tersedia. Pakai kata sandi."),
    k("BODY_TERLALU_BESAR", &[413], Aksi::Tampilkan, "Data yang dikirim terlalu besar."),
    k("FOTO_TERLALU_BESAR", &[413], Aksi::Tampilkan, "Ukuran foto melebihi 5 MB. Ambil ulang fotonya."),
    k("FORMAT_TIDAK_DIDUKUNG", &[415], Aksi::Tampilkan, "Aplikasi bermasalah. Perbarui aplikasi."),
    k("FOTO_FORMAT", &[415], Aksi::Tampilkan, "Foto harus JPEG, PNG, atau WebP."),
    k("ATURAN_TIDAK_TERPENUHI", &[422], Aksi::Tampilkan, "Permintaan tidak bisa diproses."),
    k("ACUAN_TIDAK_AKTIF", &[422], Aksi::Tampilkan, "Pasar atau komoditas ini sudah tidak dipakai. Muat ulang data acuan."),
    k("FOTO_RUSAK", &[422], Aksi::Tampilkan, "Foto tidak bisa dibaca. Ambil ulang fotonya."),
    buka("KODE_ETIK_BELUM", &[422], "kode-etik", "Setujui kode etik dulu. Harga dikirim setelahnya."),
    buka("KODE_ETIK_VERSI_LAMA", &[422], "kode-etik", "Kode etik sudah diperbarui. Baca versi terbaru."),
    k("KOORDINAT_DI_LUAR_ACEH", &[422], Aksi::Tampilkan, "Lokasi berada di luar Aceh. Periksa GPS."),
    k("MFA_BELUM_AKTIF", &[422], Aksi::Tampilkan, "Verifikasi 2 langkah belum aktif."),
    buka("MFA_BELUM_DISIAPKAN", &[422], "aktifkan-2fa", "Mulai lagi pengaturan verifikasi 2 langkah."),
    k("MFA_DIWAJIBKAN", &[422], Aksi::Tampilkan, "Verifikasi 2 langkah wajib untuk peran Anda."),
    k("MFA_KODE_SALAH", &[401, 422], Aksi::Tampilkan, "Kode salah. Coba kode terbaru."),
    k("NAMA_TIDAK_VALID", &[422], Aksi::Tampilkan, "Nama belum benar."),
    k("TELEPON_TIDAK_VALID", &[422], Aksi::Tampilkan, "Nomor telepon belum benar."),
    k("PASSWORD_LAMA_SALAH", &[422], Aksi::Tampilkan, "Kata sandi lama salah."),
    k("PASSWORD_LEMAH", &[422], Aksi::Tampilkan, "Kata sandi terlalu lemah."),
    k("PASSWORD_SALAH", &[422], Aksi::Tampilkan, "Kata sandi salah."),
    k("PASSWORD_SAMA", &[422], Aksi::Tampilkan, "Kata sandi baru harus berbeda dari yang lama."),
    buka("TAUTAN_TIDAK_BERLAKU", &[422], "masuk", "Tautan sudah dipakai atau kedaluwarsa. Minta tautan baru."),
    k("TIPE_BELUM_DIDUKUNG", &[422], Aksi::Tampilkan, "Harga grosir belum bisa dicatat."),
    k("TUGAS_TIDAK_COCOK", &[422], Aksi::Tampilkan, "Harga ini tidak cocok dengan tugasnya. Muat ulang tugas."),
    k("WAKTU_MASA_DEPAN", &[422], Aksi::Tampilkan, "Jam HP lebih cepat dari waktu sebenarnya. Perbaiki jam HP."),
    k("AKUN_TERKUNCI", &[423], Aksi::Tampilkan, "Akun terkunci sementara karena terlalu banyak percobaan."),
    buka("VERSI_KEDALUWARSA", &[426], "perbarui-aplikasi", "Aplikasi perlu diperbarui."),
    k("TERLALU_BANYAK_PERMINTAAN", &[429], Aksi::Ulangi, "Terlalu banyak permintaan. Tunggu sebentar."),
    k("KESALAHAN_SERVER", &[500], Aksi::Ulangi, "Terjadi kesalahan di server. Coba lagi nanti."),
    k("LAYANAN_TIDAK_TERSEDIA", &[503], Aksi::Ulangi, "Layanan sedang tidak tersedia. Dicoba lagi otomatis."),
    k("WAKTU_HABIS", &[504], Aksi::Ulangi, "Server terlalu lama menjawab. Dicoba lagi otomatis."),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::*;

    fn sumber(dir: &Path, isi: &mut String) {
        for f in std::fs::read_dir(dir).unwrap() {
            let p = f.unwrap().path();
            if p.is_dir() {
                sumber(&p, isi);
            } else if !p.ends_with("kode_galat.rs") {
                isi.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
    }

    /// Codes in the source: given to an error, or chosen for a kind of problem in `galat::kode`.
    #[test]
    fn the_list_has_exactly_the_codes_that_can_be_sent() {
        let mut isi = String::new();
        sumber(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut isi);
        let mut dipakai = BTreeSet::new();
        for awal in ["dengan_kode(", "aturan(", "=> "] {
            for potong in isi.split(awal).skip(1) {
                let teks = potong.trim_start();
                let Some(kode) = teks.strip_prefix('"').and_then(|t| t.split('"').next()) else {
                    continue;
                };
                let is_kode = kode.len() > 3 && kode.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
                if is_kode && (awal != "=> " || isi.contains(&format!("ProblemCode::{}", jenis(&isi, kode))))
                {
                    dipakai.insert(kode);
                }
            }
        }
        let tercatat: BTreeSet<_> = KODE.iter().map(|k| k.code).collect();
        assert_eq!(tercatat.len(), KODE.len(), "a code is listed twice");
        assert_eq!(tercatat, dipakai);
    }

    /// Kind of problem on the line that maps to `kode`.
    fn jenis<'a>(isi: &'a str, kode: &str) -> &'a str {
        let akhir = isi.find(&format!("=> \"{kode}\"")).unwrap_or_default();
        let baris = isi[..akhir].rsplit('\n').next().unwrap_or_default();
        baris
            .trim()
            .strip_prefix("ProblemCode::")
            .map_or("-", |j| j.split(' ').next().unwrap_or("-"))
    }
}
