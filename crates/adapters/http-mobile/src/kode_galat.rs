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
    k("VERSI_BERUBAH", &[409], Aksi::Tampilkan, "Harga ini sudah berubah. Lihat versi terbaru."),
    k("BUKAN_KONFLIK", &[409], Aksi::Tampilkan, "Konflik ini sudah selesai."),
    k("KUNCI_DIPAKAI_ULANG", &[422], Aksi::Tampilkan, "Kiriman ini bentrok dengan kiriman lain. Catat ulang harganya."),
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
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    use http_core::ProblemCode;

    use super::*;

    type Terkirim = BTreeMap<String, BTreeSet<u16>>;

    const JENIS: &[ProblemCode] = &[
        ProblemCode::ValidationFailed,
        ProblemCode::Unauthorized,
        ProblemCode::PermissionsChanged,
        ProblemCode::Forbidden,
        ProblemCode::PasswordChangeRequired,
        ProblemCode::MfaSetupRequired,
        ProblemCode::ImpersonationRestricted,
        ProblemCode::MfaCodeInvalid,
        ProblemCode::MfaChallengeExpired,
        ProblemCode::InvalidCredentials,
        ProblemCode::AccountLocked,
        ProblemCode::NotFound,
        ProblemCode::MethodNotAllowed,
        ProblemCode::Conflict,
        ProblemCode::BusinessRule,
        ProblemCode::UpgradeRequired,
        ProblemCode::PayloadTooLarge,
        ProblemCode::UnsupportedMediaType,
        ProblemCode::RateLimited,
        ProblemCode::Timeout,
        ProblemCode::ServiceUnavailable,
        ProblemCode::InternalError,
    ];

    fn sumber(dir: &Path, isi: &mut Vec<String>) {
        for f in std::fs::read_dir(dir).unwrap() {
            let p = f.unwrap().path();
            if p.is_dir() {
                sumber(&p, isi);
            } else if !p.ends_with("kode_galat.rs") {
                isi.push(std::fs::read_to_string(&p).unwrap());
            }
        }
    }

    fn nama(teks: &str) -> &str {
        let akhir = teks.find(|c: char| !c.is_alphanumeric() && c != '_');
        &teks[..akhir.unwrap_or(teks.len())]
    }

    /// Status of the last kind of problem named in `teks`.
    fn status_terakhir(teks: &str) -> u16 {
        let jenis = nama(
            teks.rsplit_once("ProblemCode::")
                .expect("a code without a kind")
                .1,
        );
        let cocok = JENIS.iter().find(|j| format!("{j:?}") == jenis);
        cocok
            .unwrap_or_else(|| panic!("{jenis} is missing from JENIS"))
            .status()
            .as_u16()
    }

    fn teks_pertama(argumen: &str) -> Option<&str> {
        argumen.trim_start().strip_prefix('"')?.split('"').next()
    }

    /// Name of the function or closure that `teks` ends in.
    fn pembungkus(teks: &str) -> &str {
        let awal = ["let ", "fn "]
            .iter()
            .filter_map(|k| teks.rfind(k).map(|i| i + k.len()))
            .max();
        nama(&teks[awal.expect("dengan_kode(kode) outside a function")..])
    }

    /// Codes one file gives to an error, with the status each is sent with.
    fn dari_berkas(isi: &str, hasil: &mut Terkirim) {
        let mut catat = |kode: &str, status| {
            hasil.entry(kode.into()).or_default().insert(status);
        };
        for (i, awal) in isi.match_indices(".dengan_kode(") {
            let argumen = &isi[i + awal.len()..];
            let status = status_terakhir(&isi[..i]);
            if let Some(kode) = teks_pertama(argumen) {
                catat(kode, status);
                continue;
            }
            assert!(
                argumen.starts_with("kode)"),
                "unreadable code: {}",
                &isi[i..i + 40]
            );
            let panggil = format!("{}(", pembungkus(&isi[..i]));
            isi.split(&panggil)
                .skip(1)
                .filter_map(teks_pertama)
                .for_each(|kode| catat(kode, status));
        }
    }

    fn terkirim() -> Terkirim {
        let mut isi = Vec::new();
        sumber(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut isi);
        let mut hasil = Terkirim::new();
        for berkas in &isi {
            dari_berkas(berkas, &mut hasil);
        }
        for j in JENIS {
            hasil
                .entry(crate::galat::kode(*j).into())
                .or_default()
                .insert(j.status().as_u16());
        }
        hasil
    }

    #[test]
    fn the_list_has_exactly_the_codes_that_can_be_sent() {
        let tercatat: Terkirim = KODE
            .iter()
            .map(|k| (k.code.into(), k.status.iter().copied().collect()))
            .collect();
        assert_eq!(tercatat.len(), KODE.len(), "a code is listed twice");
        let terkirim = terkirim();
        let semua: BTreeSet<_> = tercatat.keys().chain(terkirim.keys()).collect();
        let beda: Vec<_> = semua
            .into_iter()
            .filter(|k| tercatat.get(*k) != terkirim.get(*k))
            .map(|k| format!("{k}: listed {:?}, sent {:?}", tercatat.get(k), terkirim.get(k)))
            .collect();
        assert!(beda.is_empty(), "{beda:#?}");
    }

    /// A code named in the description of an answer is listed with the status of that answer.
    #[test]
    fn codes_in_the_contract_are_listed_with_their_status() {
        let teks = include_str!("../../../../openapi/mobile.json");
        let doc: serde_json::Value = serde_json::from_str(teks).unwrap();
        let mut disebut = 0;
        for (path, item) in doc["paths"].as_object().unwrap() {
            for operasi in item.as_object().unwrap().values() {
                for (status, balasan) in operasi["responses"].as_object().into_iter().flatten() {
                    let uraian = balasan["description"].as_str().unwrap_or_default();
                    let is_kode =
                        |k: &&str| k.len() > 3 && k.bytes().all(|b| b.is_ascii_uppercase() || b == b'_');
                    for kode in uraian.split('`').skip(1).step_by(2).filter(is_kode) {
                        disebut += 1;
                        let status: u16 = status.parse().unwrap();
                        let ada = KODE.iter().any(|k| k.code == kode && k.status.contains(&status));
                        assert!(ada, "{path}: {kode} with {status}");
                    }
                }
            }
        }
        assert!(disebut > 0, "no code found in the contract");
    }
}
