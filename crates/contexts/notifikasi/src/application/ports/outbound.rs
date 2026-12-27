//! What this context needs from storage and from the push service.

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{Principal, RepoError};
use uuid::Uuid;

use super::inbound::PerangkatTerdaftar;
use crate::domain::perangkat::{Platform, TokenPush};
use crate::domain::push::{IsiPush, JenisPush};

#[derive(Debug, Clone)]
pub struct PerangkatBaru {
    pub pengguna_id: Uuid,
    pub sesi_id: Uuid,
    pub perangkat_id: Uuid,
    pub platform: Platform,
    pub token: TokenPush,
    pub topik: Vec<JenisPush>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JejakPerangkat {
    Didaftarkan,
    Dihapus,
}

#[async_trait]
pub trait PerangkatUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn PerangkatTx>, RepoError>;
}

/// One unit of work; dropping it without [`PerangkatTx::commit`] undoes everything.
#[async_trait]
pub trait PerangkatTx: Send {
    async fn is_sesi_hidup(&mut self, pengguna_id: Uuid, sesi_id: Uuid) -> Result<bool, RepoError>;
    /// One row per account and phone. Rows of others with this phone or token are removed.
    async fn simpan(&mut self, perangkat: &PerangkatBaru) -> Result<PerangkatTerdaftar, RepoError>;
    /// `false` also when it belongs to somebody else.
    async fn hapus(&mut self, pengguna_id: Uuid, id: Uuid) -> Result<bool, RepoError>;
    async fn audit(
        &mut self,
        pelaku: &Principal,
        pengguna_id: Uuid,
        id: Uuid,
        jejak: JejakPerangkat,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

/// A notification claimed for sending to one phone.
#[derive(Debug, Clone)]
pub struct PesanAntre {
    pub id: i64,
    /// This attempt, counted from 1.
    pub percobaan: i32,
    /// The same for every attempt, so that a phone can ignore a second copy.
    pub kunci: Uuid,
    pub jenis: JenisPush,
    /// Ids of the tasks, prices or version it is about; never empty.
    pub rujukan: Vec<String>,
    pub perangkat_id: Uuid,
    pub token: TokenPush,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HasilPesan {
    Terkirim,
    /// Not sent and not tried again, because this server cannot send.
    Dicatat(String),
    Ulang {
        pada: DateTime<Utc>,
        sebab: String,
    },
    Gagal(String),
    /// Forget the phone, unless it has another token by now.
    TokenMati,
}

#[derive(Debug, Clone, Copy)]
pub struct Klaim {
    pub kini: DateTime<Utc>,
    pub hanya_mendesak: bool,
    pub batas: i64,
    /// Until then no other worker takes the same notification.
    pub sewa_sampai: DateTime<Utc>,
}

#[async_trait]
pub trait AntreanPush: Send + Sync {
    /// Announce tasks due before `tenggat_sebelum` and a new code of ethics, each once.
    async fn ingatkan(&self, kini: DateTime<Utc>, tenggat_sebelum: DateTime<Utc>) -> Result<(), RepoError>;
    /// Claim what is due, urgent first. What is no longer of use, or whose session has ended, is cancelled instead.
    async fn klaim(&self, k: &Klaim) -> Result<Vec<PesanAntre>, RepoError>;
    async fn tandai(&self, pesan: &PesanAntre, hasil: &HasilPesan) -> Result<(), RepoError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kiriman<'a> {
    pub token: &'a TokenPush,
    pub jenis: JenisPush,
    pub id: &'a str,
    pub kunci: Uuid,
    pub isi: IsiPush,
}

/// Why a message was not delivered. The reasons never contain the token or the answer of the service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GalatPush {
    TokenMati,
    Sementara { sebab: String, tunggu: Option<Duration> },
    Tetap(String),
}

#[async_trait]
pub trait PengirimPush: Send + Sync {
    fn is_aktif(&self) -> bool;
    async fn kirim(&self, kiriman: &Kiriman<'_>) -> Result<(), GalatPush>;
}
