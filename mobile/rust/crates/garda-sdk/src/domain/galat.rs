//! Galat yang sudah berupa tindakan: layar tidak perlu mengenal kode atau status HTTP.

use std::fmt;

use serde_json::Value;

use crate::kontrak::Layar;
use crate::kontrak::kode_galat::KODE_GALAT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aksi {
    /// Perbarui token sekali, lalu ulangi.
    Refresh,
    /// Aman dikirim lagi nanti, setelah `coba_lagi_detik` bila ada.
    Ulangi,
    BukaLayar(Layar),
    Tampilkan,
}

/// Asal galat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jenis {
    /// Dijawab server dengan `{error}`.
    Server {
        status: u16,
        kode: String,
    },
    /// Dijawab, tetapi bukan dalam bentuk kontrak: halaman proxy, terpotong, atau field wajib hilang.
    BalasanRusak {
        status: u16,
    },
    BalasanTerlaluBesar,
    /// Tidak ada jawaban: tanpa sinyal, DNS, atau koneksi putus.
    Jaringan,
    WaktuHabis,
    /// Sertifikat server tidak sah.
    Sertifikat,
    AlamatDitolak,
    PenyimpananPenuh,
    /// Berkas DB ada, tetapi kuncinya hilang dari brankas atau tidak cocok.
    KunciHilang,
    Penyimpanan,
    Brankas,
}

/// `Debug` sengaja tanpa pesan dan rincian: keduanya bisa memuat harga atau isian pengguna.
#[derive(Clone, PartialEq)]
pub struct Galat {
    pub jenis: Jenis,
    pub aksi: Aksi,
    /// Teks untuk pengguna.
    pub pesan: String,
    /// `details` dari server, mis. field yang salah.
    pub rincian: Box<Value>,
    pub request_id: Option<String>,
    pub coba_lagi_detik: Option<u32>,
}

impl Galat {
    pub fn lokal(jenis: Jenis) -> Self {
        let (aksi, pesan) = match &jenis {
            Jenis::Jaringan => (Aksi::Ulangi, "Tidak ada sinyal. Coba lagi saat tersambung."),
            Jenis::WaktuHabis => (Aksi::Ulangi, "Server terlalu lama menjawab. Coba lagi."),
            Jenis::Sertifikat => (
                Aksi::Tampilkan,
                "Koneksi tidak aman. Ganti jaringan, lalu coba lagi.",
            ),
            Jenis::BalasanRusak { status } | Jenis::Server { status, .. } => menurut_status(*status),
            Jenis::PenyimpananPenuh => (
                Aksi::Tampilkan,
                "Penyimpanan ponsel penuh. Kosongkan ruang, lalu coba lagi.",
            ),
            Jenis::KunciHilang => (
                Aksi::BukaLayar(Layar::Masuk),
                "Data di ponsel ini tidak bisa dibuka. Masuk lagi.",
            ),
            Jenis::BalasanTerlaluBesar | Jenis::AlamatDitolak | Jenis::Penyimpanan | Jenis::Brankas => {
                (Aksi::Tampilkan, "Aplikasi bermasalah. Tutup lalu buka lagi.")
            }
        };
        Self {
            jenis,
            aksi,
            pesan: pesan.into(),
            rincian: Box::default(),
            request_id: None,
            coba_lagi_detik: None,
        }
    }

    /// Tindakan dan teks dari kontrak. Kode yang belum dikenal memakai status HTTP-nya, jadi server boleh menambah kode.
    pub fn server(status: u16, kode: &str) -> Self {
        let umum = Self::lokal(Jenis::Server {
            status,
            kode: kode.into(),
        });
        match KODE_GALAT.iter().find(|(k, ..)| *k == kode) {
            Some((_, aksi, teks)) => Self {
                aksi: *aksi,
                pesan: (*teks).into(),
                ..umum
            },
            None => umum,
        }
    }
}

fn menurut_status(status: u16) -> (Aksi, &'static str) {
    match status {
        401 => (Aksi::Refresh, "Sesi berakhir. Silakan masuk lagi."),
        426 => (
            Aksi::BukaLayar(Layar::PerbaruiAplikasi),
            "Aplikasi perlu diperbarui.",
        ),
        408 | 429 | 500..=599 => (Aksi::Ulangi, "Server sedang bermasalah. Coba lagi nanti."),
        // Balasan sukses yang tidak terbaca: mengulang akan memberi jawaban yang sama.
        _ => (Aksi::Tampilkan, "Permintaan tidak bisa diproses."),
    }
}

impl fmt::Debug for Galat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Galat")
            .field("jenis", &self.jenis)
            .field("aksi", &self.aksi)
            .field("request_id", &self.request_id)
            .field("coba_lagi_detik", &self.coba_lagi_detik)
            .finish_non_exhaustive()
    }
}

impl fmt::Display for Galat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for Galat {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_of_the_contract_has_its_action_and_text() {
        let kontrak: Value =
            serde_json::from_str(include_str!("../../../../../../openapi/mobile.json")).unwrap();
        let daftar = kontrak["components"]["x-kode-galat"].as_array().unwrap();
        assert!(!daftar.is_empty());
        for k in daftar {
            for status in k["status"].as_array().unwrap() {
                let g = Galat::server(status.as_u64().unwrap() as u16, k["code"].as_str().unwrap());
                let (aksi, layar) = match g.aksi {
                    Aksi::Refresh => ("REFRESH", None),
                    Aksi::Ulangi => ("ULANGI", None),
                    Aksi::Tampilkan => ("TAMPILKAN", None),
                    Aksi::BukaLayar(l) => ("BUKA_LAYAR", Some(l.nama())),
                };
                assert_eq!(
                    (k["aksi"].as_str(), k["layar"].as_str()),
                    (Some(aksi), layar),
                    "{k}"
                );
                assert_eq!(k["teks"].as_str(), Some(g.pesan.as_str()));
            }
        }
    }

    #[test]
    fn an_unknown_code_falls_back_to_its_status() {
        for (status, aksi) in [
            (401, Aksi::Refresh),
            (418, Aksi::Tampilkan),
            (426, Aksi::BukaLayar(Layar::PerbaruiAplikasi)),
            (429, Aksi::Ulangi),
            (503, Aksi::Ulangi),
            (0, Aksi::Tampilkan),
        ] {
            for kode in ["KODE_KARANGAN", "", "\u{0}🦀"] {
                let g = Galat::server(status, kode);
                assert_eq!(g.aksi, aksi, "{status}");
                assert!(!g.pesan.is_empty());
            }
        }
    }

    #[test]
    fn debug_leaves_out_what_the_user_typed() {
        let g = Galat {
            pesan: "RAHASIA".into(),
            rincian: Box::new("RAHASIA".into()),
            ..Galat::server(422, "X")
        };
        assert!(!format!("{g:?} {g}").contains("RAHASIA"));
    }
}
