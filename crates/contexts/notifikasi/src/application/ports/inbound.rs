//! What an API or the worker can ask of this context.

use async_trait::async_trait;
use kernel::{Principal, RepoError};
use uuid::Uuid;

use crate::application::NotifikasiError;

#[derive(Debug, Clone)]
pub struct DaftarPerangkatCommand {
    pub pelaku: Principal,
    pub pengguna_id: Uuid,
    pub sesi_id: Option<Uuid>,
    pub perangkat_id: Uuid,
    pub platform: String,
    pub token: String,
    pub topik: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerangkatTerdaftar {
    pub id: Uuid,
    pub is_baru: bool,
}

/// Register the phone of the caller, or refresh its token. Whoever used the phone or the token before loses it.
#[async_trait]
pub trait DaftarPerangkat: Send + Sync {
    async fn jalankan(&self, cmd: DaftarPerangkatCommand) -> Result<PerangkatTerdaftar, NotifikasiError>;
}

#[derive(Debug, Clone)]
pub struct HapusPerangkatCommand {
    pub pelaku: Principal,
    pub pengguna_id: Uuid,
    pub id: Uuid,
}

#[async_trait]
pub trait HapusPerangkat: Send + Sync {
    async fn jalankan(&self, cmd: HapusPerangkatCommand) -> Result<(), NotifikasiError>;
}

/// What became of the notifications of one round.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HasilPutaran {
    pub terkirim: u32,
    pub dicatat: u32,
    pub diulang: u32,
    pub gagal: u32,
    /// Phones the push service no longer knows.
    pub token_mati: u32,
}

/// One round of the worker: queue what is due by the clock, then send what is waiting.
#[async_trait]
pub trait KirimPush: Send + Sync {
    async fn jalankan(&self) -> Result<HasilPutaran, RepoError>;
}
