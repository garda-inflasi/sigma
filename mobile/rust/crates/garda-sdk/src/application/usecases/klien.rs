//! Satu jalur untuk semua permintaan: mengulang, membuka amplop, dan mengubah galat menjadi tindakan.

use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::application::ports::{Balasan, Jam, Metode, PembuatId, Permintaan, Tenggat, Transport};
use crate::domain::galat::{Aksi, Galat, Jenis};

const BATAS_BALASAN: usize = 4 * 1024 * 1024;
const PERCOBAAN: u32 = 3;
const JEDA_AWAL_MS: u64 = 500;
/// Jeda lebih lama dari ini tidak ditunggu di sini; pemanggil yang memutuskan dari `coba_lagi_detik`.
const JEDA_TERLAMA: Duration = Duration::from_secs(10);

impl Permintaan {
    pub fn baru(metode: Metode, path: impl Into<String>) -> Self {
        Self {
            metode,
            path: path.into(),
            kueri: Vec::new(),
            akses: None,
            kunci_idempotensi: None,
            etag: None,
            versi_entri: None,
            json: None,
            tenggat: Tenggat::Biasa,
            batas_balasan: BATAS_BALASAN,
        }
    }

    /// Mengirim ulang tidak menggandakan apa pun di server.
    fn is_aman_diulang(&self) -> bool {
        self.metode == Metode::Get || self.kunci_idempotensi.is_some()
    }
}

/// `data` dari balasan sukses, masih mentah.
pub struct Jawaban {
    pub status: u16,
    pub data: Value,
    pub kursor: Option<String>,
    pub request_id: Option<String>,
    pub etag: Option<String>,
    pub waktu_server: Option<chrono::DateTime<chrono::Utc>>,
}

impl std::fmt::Debug for Jawaban {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Jawaban({}, {:?})", self.status, self.request_id)
    }
}

impl Jawaban {
    pub fn baca<T: DeserializeOwned>(&self) -> Result<T, Galat> {
        T::deserialize(&self.data).map_err(|_| {
            let rusak = Galat::lokal(Jenis::BalasanRusak { status: self.status });
            Galat {
                request_id: self.request_id.clone(),
                ..rusak
            }
        })
    }
}

pub struct Klien {
    transport: Arc<dyn Transport>,
    jam: Arc<dyn Jam>,
    id: Arc<dyn PembuatId>,
}

impl std::fmt::Debug for Klien {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Klien")
    }
}

impl Klien {
    pub fn baru(transport: Arc<dyn Transport>, jam: Arc<dyn Jam>, id: Arc<dyn PembuatId>) -> Self {
        Self { transport, jam, id }
    }

    pub async fn minta(&self, p: &Permintaan) -> Result<Jawaban, Galat> {
        let mut ke = 1;
        loop {
            let mulai = self.jam.sekarang();
            let hasil = match self.transport.kirim(p).await {
                Ok(b) => buka_amplop(b),
                Err(jenis) => Err(Galat::lokal(jenis)),
            };
            let ms = (self.jam.sekarang() - mulai).num_milliseconds();
            let galat = match hasil {
                Ok(j) => {
                    tracing::debug!(permintaan = ?p, status = j.status, ms, request_id = ?j.request_id, "selesai");
                    return Ok(j);
                }
                Err(g) => g,
            };
            tracing::warn!(permintaan = ?p, ke, ms, galat = ?galat, "gagal");
            let jeda = self.jeda(ke, galat.coba_lagi_detik);
            if galat.aksi != Aksi::Ulangi || !p.is_aman_diulang() || ke == PERCOBAAN || jeda > JEDA_TERLAMA {
                return Err(galat);
            }
            self.jam.tidur(jeda).await;
            ke += 1;
        }
    }

    /// 0,5 lalu 1 detik, ditambah acak sampai dua kalinya, supaya banyak ponsel tidak mengulang bersamaan. `Retry-After`
    /// menjadi batas bawahnya.
    fn jeda(&self, ke: u32, coba_lagi_detik: Option<u32>) -> Duration {
        let dasar = match coba_lagi_detik {
            Some(d) => u64::from(d) * 1000,
            None => JEDA_AWAL_MS << (ke - 1),
        };
        let sebar = if coba_lagi_detik.is_some() {
            JEDA_AWAL_MS
        } else {
            dasar
        };
        Duration::from_millis(dasar + self.id.acak(sebar))
    }
}

#[derive(Deserialize)]
struct Meta {
    request_id: Option<String>,
}

#[derive(Deserialize)]
struct Amplop {
    data: Value,
    next_cursor: Option<String>,
    meta: Option<Meta>,
}

#[derive(Deserialize)]
struct AmplopGalat {
    error: IsiGalat,
}

#[derive(Deserialize)]
struct IsiGalat {
    code: String,
    #[serde(default)]
    details: Value,
    request_id: Option<String>,
}

/// Satu-satunya tempat `{data, meta}` dan `{error}` dibuka.
fn buka_amplop(b: Balasan) -> Result<Jawaban, Galat> {
    let status = b.status;
    let mut jawaban = Jawaban {
        status,
        data: Value::Null,
        kursor: None,
        request_id: None,
        etag: b.etag,
        waktu_server: b.waktu_server,
    };
    // 204 dan 304 tidak punya isi.
    if status == 304 || (status == 204 && b.isi.is_empty()) {
        return Ok(jawaban);
    }
    let rusak = || Galat {
        coba_lagi_detik: b.coba_lagi_detik,
        ..Galat::lokal(Jenis::BalasanRusak { status })
    };
    if (200..300).contains(&status) {
        let a: Amplop = serde_json::from_slice(&b.isi).map_err(|_| rusak())?;
        jawaban.data = a.data;
        jawaban.kursor = a.next_cursor;
        jawaban.request_id = a.meta.and_then(|m| m.request_id);
        return Ok(jawaban);
    }
    let e = serde_json::from_slice::<AmplopGalat>(&b.isi)
        .map_err(|_| rusak())?
        .error;
    Err(Galat {
        rincian: Box::new(e.details),
        request_id: e.request_id,
        coba_lagi_detik: b.coba_lagi_detik,
        ..Galat::server(status, &e.code)
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::application::usecases::tiruan::{JamTiruan, Lingkungan, balasan, galat};

    fn kirim_harga() -> Permintaan {
        Permintaan {
            kunci_idempotensi: Some("k".into()),
            ..Permintaan::baru(Metode::Post, "/v1/lapangan/harga")
        }
    }

    #[tokio::test]
    async fn the_envelope_is_opened_and_unknown_fields_are_ignored() {
        let isi =
            json!({"data": {"a": 1}, "next_cursor": "n", "meta": {"request_id": "r", "baru": 1}, "lain": []});
        let l = Lingkungan::baru([Ok(balasan(200, &isi))]);
        let j = l
            .klien
            .minta(&Permintaan::baru(Metode::Get, "/v1/x"))
            .await
            .unwrap();
        assert_eq!(
            (j.data, j.kursor.as_deref(), j.request_id.as_deref()),
            (json!({"a": 1}), Some("n"), Some("r"))
        );
    }

    #[tokio::test]
    async fn an_error_keeps_its_request_id_and_details() {
        let l = Lingkungan::baru([Ok(galat(409, "HARGA_KONFLIK"))]);
        let g = l.klien.minta(&kirim_harga()).await.unwrap_err();
        assert_eq!(g.aksi, Aksi::BukaLayar(crate::kontrak::Layar::SelesaikanKonflik));
        assert_eq!(
            (g.request_id.as_deref(), &g.rincian["field"]),
            (Some("r-1"), &json!("x"))
        );
        assert_eq!(l.transport.jumlah(), 1);
    }

    #[tokio::test]
    async fn broken_truncated_and_foreign_answers_are_typed_errors() {
        for (status, isi) in [
            (200, &b""[..]),
            (200, b"{\"data\": {\"a\": "),
            (200, b"{\"meta\": {}}"),
            (200, b"<html>login wifi</html>"),
            (200, b"\xff\xfe\x00"),
            (404, b"[]"),
            (404, b"{\"error\": \"teks\"}"),
        ] {
            let l = Lingkungan::baru([Ok(Balasan {
                isi: isi.to_vec(),
                ..balasan(status, &json!(null))
            })]);
            let g = l
                .klien
                .minta(&Permintaan::baru(Metode::Get, "/v1/x"))
                .await
                .unwrap_err();
            assert_eq!(g.jenis, Jenis::BalasanRusak { status });
        }
        // Setiap potongan dari balasan yang sah, dan sarang yang sangat dalam.
        let utuh = json!({"data": {"a": [1, "é"]}, "meta": {"request_id": "r"}})
            .to_string()
            .into_bytes();
        let dalam = [b"{\"data\":".to_vec(), vec![b'['; 200_000]].concat();
        for isi in (0..utuh.len()).map(|n| utuh[..n].to_vec()).chain([dalam]) {
            assert!(
                buka_amplop(Balasan {
                    isi,
                    ..balasan(200, &json!(null))
                })
                .is_err()
            );
        }
    }

    #[tokio::test]
    async fn only_get_and_idempotent_requests_are_repeated() {
        for (p, jumlah) in [
            (Permintaan::baru(Metode::Get, "/v1/x"), 3),
            (kirim_harga(), 3),
            (Permintaan::baru(Metode::Post, "/v1/auth/login"), 1),
            (Permintaan::baru(Metode::Patch, "/v1/auth/me"), 1),
        ] {
            let l = Lingkungan::baru([
                Err(Jenis::Jaringan),
                Ok(galat(503, "LAYANAN_TIDAK_TERSEDIA")),
                Err(Jenis::WaktuHabis),
            ]);
            assert!(l.klien.minta(&p).await.is_err());
            assert_eq!(l.transport.jumlah(), jumlah, "{p:?}");
        }
    }

    #[tokio::test]
    async fn pauses_grow_with_jitter_and_respect_retry_after() {
        let l = Lingkungan::baru([
            Err(Jenis::Jaringan),
            Err(Jenis::Jaringan),
            Ok(balasan(200, &json!({"data": 1}))),
        ]);
        l.klien.minta(&kirim_harga()).await.unwrap();
        // Tiruan selalu memberi angka acak terbesar.
        assert_eq!(l.jam.tidur_ms(), [999, 1999]);

        let sibuk = |detik| {
            Ok(Balasan {
                coba_lagi_detik: Some(detik),
                ..galat(429, "TERLALU_BANYAK_PERMINTAAN")
            })
        };
        let l = Lingkungan::baru([sibuk(3), Ok(balasan(200, &json!({"data": 1})))]);
        l.klien.minta(&kirim_harga()).await.unwrap();
        assert!(l.jam.tidur_ms()[0] >= 3000);

        let l = Lingkungan::baru([sibuk(60)]);
        let g = l.klien.minta(&kirim_harga()).await.unwrap_err();
        assert_eq!((g.coba_lagi_detik, l.jam.tidur_ms().len()), (Some(60), 0));
        let _: &JamTiruan = &l.jam;
    }

    #[tokio::test]
    async fn a_bad_certificate_is_never_retried() {
        let l = Lingkungan::baru([Err(Jenis::Sertifikat)]);
        assert_eq!(
            l.klien.minta(&kirim_harga()).await.unwrap_err().jenis,
            Jenis::Sertifikat
        );
        assert_eq!(l.transport.jumlah(), 1);
    }
}
