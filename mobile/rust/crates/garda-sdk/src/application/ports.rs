//! Yang dibutuhkan use case dari luar. Semuanya punya tiruan di tes, jadi alurnya diuji tanpa ponsel dan jaringan.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::galat::{Galat, Jenis};
use crate::domain::rahasia::Rahasia;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metode {
    Get,
    Post,
    Patch,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tenggat {
    Biasa,
    Foto,
}

/// `Debug` hanya memuat metode dan path.
#[derive(Clone)]
pub struct Permintaan {
    pub metode: Metode,
    /// Path tanpa kueri, diawali `/v1/`.
    pub path: String,
    pub kueri: Vec<(&'static str, String)>,
    pub akses: Option<Rahasia>,
    pub kunci_idempotensi: Option<String>,
    pub etag: Option<String>,
    pub versi_entri: Option<i32>,
    pub json: Option<Vec<u8>>,
    pub tenggat: Tenggat,
    pub batas_balasan: usize,
}

impl std::fmt::Debug for Permintaan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {}", self.metode, self.path)
    }
}

/// Balasan HTTP apa pun statusnya; amplopnya dibuka [`Klien`](crate::application::usecases::klien::Klien).
pub struct Balasan {
    pub status: u16,
    pub isi: Vec<u8>,
    pub etag: Option<String>,
    pub waktu_server: Option<DateTime<Utc>>,
    pub coba_lagi_detik: Option<u32>,
}

impl std::fmt::Debug for Balasan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({} byte)", self.status, self.isi.len())
    }
}

#[async_trait]
pub trait Transport: Send + Sync {
    /// `Err` hanya bila tidak ada balasan utuh: jaringan, waktu habis, sertifikat, atau balasan melebihi batas.
    async fn kirim(&self, p: &Permintaan) -> Result<Balasan, Jenis>;
}

/// Keychain atau Keystore, dijalankan Dart. Diberikan per panggilan karena callback-nya mati bersama isolate pemiliknya.
#[async_trait]
pub trait BrankasToken: Send + Sync {
    /// `Ok(None)` bila belum pernah ditulis.
    async fn baca(&self, kunci: &str) -> Result<Option<Rahasia>, Galat>;
    async fn tulis(&self, kunci: &str, nilai: &Rahasia) -> Result<(), Galat>;
}

#[async_trait]
pub trait Jam: Send + Sync {
    fn sekarang(&self) -> DateTime<Utc>;
    async fn tidur(&self, lama: Duration);
}

pub trait PembuatId: Send + Sync {
    /// 256 bit dari sumber acak sistem, 64 digit hex.
    fn kunci(&self) -> Result<Rahasia, Galat>;
    /// Angka acak di bawah `batas`, untuk menyebar jeda ulang.
    fn acak(&self, batas: u64) -> u64;
}

/// Isi terakhir dari satu sumber data, untuk dibuka saat luring.
#[derive(Clone, PartialEq, Eq)]
pub struct Cache {
    /// Isi `data`, JSON.
    pub isi: Vec<u8>,
    pub etag: Option<String>,
    pub waktu_server: DateTime<Utc>,
}

impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cache({} byte, {})", self.isi.len(), self.waktu_server)
    }
}

/// Penyimpanan milik satu akun.
pub trait Simpanan: Send + Sync {
    fn baca_cache(&self, sumber: &str) -> Result<Option<Cache>, Galat>;
    fn tulis_cache(&self, sumber: &str, cache: &Cache) -> Result<(), Galat>;
}

pub trait PembukaSimpanan: Send + Sync {
    /// Berkas akun ini sudah ada di ponsel.
    fn ada(&self, akun: uuid::Uuid) -> bool;
    fn buka(&self, akun: uuid::Uuid, kunci: &Rahasia) -> Result<Arc<dyn Simpanan>, Galat>;
}
