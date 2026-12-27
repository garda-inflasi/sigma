//! What an API can ask of this context.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::Principal;
use uuid::Uuid;

use super::outbound::{AsalEntri, EntriDiterima, EntriSaya, EntriTerkunci, RincianEntri, VersiEntri};
use crate::application::HargaError;
use crate::domain::bentrok::{Pembanding, RincianKonflik};
use crate::domain::kiriman::KirimanMentah;
use crate::domain::status::{EntriId, StatusEntri};

/// How an application treats a price that differs from the one of another officer. The calculation is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kebijakan {
    /// Nothing is stored and the officer is asked; `pertahankan` stores it after all, marked for the validator.
    /// A key that was used before answers with its entry, whatever was sent.
    Web { pertahankan: bool },
    /// The code of ethics must be agreed to, the price is stored as [`StatusEntri::Konflik`], and a used key
    /// answers only to the same content.
    Lapangan,
}

#[derive(Debug, Clone)]
pub struct KirimHargaCommand {
    pub petugas_id: Uuid,
    /// For the audit trail, with the real person behind an impersonated session.
    pub pelaku: Principal,
    pub kunci: Option<String>,
    pub tugas_id: Option<String>,
    pub kiriman: KirimanMentah,
    pub perangkat_id: Option<Uuid>,
    pub versi_app: Option<String>,
    pub kebijakan: Kebijakan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EntriTersimpan {
    pub id: EntriId,
    pub kunci: Option<String>,
    pub status: StatusEntri,
    pub versi: i32,
    pub dalam_geofence: bool,
    pub jarak_m: Option<i64>,
    pub diterima_pada: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum HasilKirim {
    Tersimpan(EntriTersimpan),
    /// The key was used before: nothing new was written.
    Diulang(EntriTersimpan),
    /// Stored, but the officer has to settle it. `true` when it is sent again; the answer stays the same.
    Konflik(EntriTersimpan, RincianKonflik, bool),
    /// Not stored ([`Kebijakan::Web`]).
    Bentrok(Pembanding),
}

#[async_trait]
pub trait KirimHarga: Send + Sync {
    async fn jalankan(&self, cmd: KirimHargaCommand) -> Result<HasilKirim, HargaError>;
}

/// Filters as text; blank means not given.
#[derive(Debug, Clone, Default)]
pub struct HargaSayaQuery {
    pub petugas_id: Uuid,
    pub status: Option<String>,
    /// Calendar day in Aceh, `YYYY-MM-DD`.
    pub tanggal: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HalamanSaya {
    pub entri: Vec<EntriSaya>,
    pub next_cursor: Option<String>,
}

/// Own entries only, whatever the role may see elsewhere.
#[async_trait]
pub trait HargaSaya: Send + Sync {
    async fn jalankan(&self, query: HargaSayaQuery) -> Result<HalamanSaya, HargaError>;
}

/// An entry after its officer changed it, or as it already was.
#[derive(Debug, Clone, PartialEq)]
pub struct EntriDiubah {
    pub entri: EntriTersimpan,
    pub harga: i32,
    pub catatan: Option<String>,
}

impl From<EntriTerkunci> for EntriDiubah {
    fn from(e: EntriTerkunci) -> Self {
        Self {
            entri: e.entri,
            harga: e.kiriman.isi.harga.nilai(),
            catatan: e.kiriman.catatan,
        }
    }
}

#[derive(Debug, Clone)]
pub struct UbahHargaCommand {
    pub petugas_id: Uuid,
    pub pelaku: Principal,
    pub id: EntriId,
    /// Version the officer saw.
    pub versi: i32,
    pub harga: i64,
    pub alasan: String,
}

#[async_trait]
pub trait UbahHarga: Send + Sync {
    async fn jalankan(&self, cmd: UbahHargaCommand) -> Result<EntriDiubah, HargaError>;
}

#[derive(Debug, Clone)]
pub struct CatatanKonflikCommand {
    pub petugas_id: Uuid,
    pub pelaku: Principal,
    pub id: EntriId,
    pub catatan: String,
}

/// Keep the price of a conflict and explain it to the validator.
#[async_trait]
pub trait CatatanKonflik: Send + Sync {
    async fn jalankan(&self, cmd: CatatanKonflikCommand) -> Result<EntriDiubah, HargaError>;
}

/// One entry, for a reader.
#[derive(Debug, Clone, Copy)]
pub struct EntriQuery {
    pub id: EntriId,
    pub pemanggil_id: Uuid,
    /// Permission `harga.lihat`: entries within the scope of the role, and names. Otherwise only their own entries.
    pub lihat_semua: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DetailEntri {
    pub rincian: RincianEntri,
    /// Of an entry in conflict, as it is now. Its name is not for the officer.
    pub pembanding: Option<Pembanding>,
}

#[async_trait]
pub trait DetailHarga: Send + Sync {
    async fn jalankan(&self, q: EntriQuery) -> Result<DetailEntri, HargaError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LangkahHarga {
    pub status: StatusEntri,
    pub waktu: DateTime<Utc>,
    /// Role, or name for who may know it.
    pub oleh: String,
    pub alasan: Option<String>,
}

/// Status changes, oldest first.
#[async_trait]
pub trait RiwayatHarga: Send + Sync {
    async fn jalankan(&self, q: EntriQuery) -> Result<Vec<LangkahHarga>, HargaError>;
}

/// Versions, oldest first.
#[async_trait]
pub trait VersiHarga: Send + Sync {
    async fn jalankan(&self, q: EntriQuery) -> Result<Vec<VersiEntri>, HargaError>;
}

#[async_trait]
pub trait AsalHarga: Send + Sync {
    async fn jalankan(&self, q: EntriQuery) -> Result<AsalEntri, HargaError>;
}

#[derive(Debug)]
pub struct KirimBanyakCommand {
    pub kiriman: Vec<KirimHargaCommand>,
    /// No price is started after this.
    pub tenggat: DateTime<Utc>,
}

/// Send the queue of a phone. Every price stands on its own; the oldest goes first.
#[async_trait]
pub trait KirimBanyakHarga: Send + Sync {
    /// One answer per price, in the order they were given.
    async fn jalankan(&self, cmd: KirimBanyakCommand) -> Vec<Result<HasilKirim, HargaError>>;
}

#[derive(Debug, Clone)]
pub struct CekKirimanQuery {
    pub petugas_id: Uuid,
    pub kunci: Vec<String>,
}

/// Which of these keys arrived. A key of somebody else is not among them.
#[async_trait]
pub trait CekKiriman: Send + Sync {
    async fn jalankan(&self, q: CekKirimanQuery) -> Result<Vec<EntriDiterima>, HargaError>;
}
