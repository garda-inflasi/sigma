//! What an API can ask of this context.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::Principal;
use uuid::Uuid;

use super::outbound::{Penerima, RincianKomoditas};
use crate::application::LapanganError;
use crate::domain::acuan::Acuan;
use crate::domain::foto::{AksesFoto, Foto, Ukuran};
use crate::domain::kinerja::{Kinerja, Periode};
use crate::domain::kode_etik::KodeEtik;
use crate::domain::tugas::{AlasanLewat, Cakupan, RencanaTugas, StatusTugas, Tugas, TugasId};

/// Task with its status at the moment of the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TugasTerbaca {
    pub tugas: Tugas,
    pub status: StatusTugas,
}

#[derive(Debug, Clone, Default)]
pub struct TugasSayaQuery {
    pub cakupan: Cakupan,
    /// Statuses separated by commas; blank means all.
    pub status: Option<String>,
}

/// Open tasks first, the most urgent one at the top.
#[async_trait]
pub trait TugasSaya: Send + Sync {
    async fn jalankan(&self, query: TugasSayaQuery) -> Result<Vec<TugasTerbaca>, LapanganError>;
}

#[derive(Debug, Clone)]
pub struct DetailTugasQuery {
    pub cakupan: Cakupan,
    /// Id, or the older code.
    pub rujukan: String,
}

#[async_trait]
pub trait DetailTugas: Send + Sync {
    async fn jalankan(
        &self,
        query: DetailTugasQuery,
    ) -> Result<(TugasTerbaca, Vec<RincianKomoditas>), LapanganError>;
}

#[derive(Debug, Clone)]
pub struct SelesaikanTugasCommand {
    pub aktor_id: Uuid,
    pub pelaku: Principal,
    pub cakupan: Cakupan,
    pub tugas_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HasilSelesai {
    pub diperbarui: Vec<TugasId>,
    /// With the id as it was sent, which may be no id at all.
    pub dilewati: Vec<(String, AlasanLewat)>,
}

/// Close every task that has all its prices and tell why the others stay open.
#[async_trait]
pub trait SelesaikanTugas: Send + Sync {
    async fn jalankan(&self, cmd: SelesaikanTugasCommand) -> Result<HasilSelesai, LapanganError>;
}

#[derive(Debug, Clone)]
pub struct BuatTugasCommand {
    pub aktor_id: Uuid,
    pub pelaku: Principal,
    pub cakupan: Cakupan,
    pub rencana: RencanaTugas,
    /// Each gets a task of their own.
    pub petugas_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HasilBuat {
    pub dibuat: Vec<(TugasId, Uuid)>,
    /// Officers who already have this very task open, so repeating a request adds nothing.
    pub sudah_ada: Vec<Uuid>,
}

/// Give one task to one or more officers, all of them or none.
#[async_trait]
pub trait BuatTugas: Send + Sync {
    async fn jalankan(&self, cmd: BuatTugasCommand) -> Result<HasilBuat, LapanganError>;
}

/// Fields left out keep their value.
#[derive(Debug, Clone, Default)]
pub struct UbahanTugas {
    pub judul: Option<String>,
    pub pasar_id: Option<String>,
    pub petugas_id: Option<Uuid>,
    pub komoditas: Option<Vec<String>>,
    pub tipe: Option<String>,
    pub tenggat: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct UbahTugasCommand {
    pub aktor_id: Uuid,
    pub pelaku: Principal,
    pub cakupan: Cakupan,
    pub tugas_id: String,
    pub ubahan: UbahanTugas,
}

/// Change an open task. Once a price was recorded for it only its title and deadline can change.
#[async_trait]
pub trait UbahTugas: Send + Sync {
    async fn jalankan(&self, cmd: UbahTugasCommand) -> Result<TugasId, LapanganError>;
}

/// Officers the caller can give tasks to.
#[async_trait]
pub trait PenerimaTugas: Send + Sync {
    async fn jalankan(&self, cakupan: &Cakupan) -> Result<Vec<Penerima>, LapanganError>;
}

/// How many of the tasks the caller can see.
#[async_trait]
pub trait JangkauanTugas: Send + Sync {
    async fn jalankan(&self, tugas_ids: &[TugasId], cakupan: &Cakupan) -> Result<usize, LapanganError>;
}

/// Reference data to work with offline, at most about a minute old.
#[async_trait]
pub trait AcuanLapangan: Send + Sync {
    async fn jalankan(&self) -> Result<Acuan, LapanganError>;
}

/// The code of ethics in force, and whether this account agreed to it.
#[async_trait]
pub trait KodeEtikAktif: Send + Sync {
    async fn jalankan(&self, pengguna_id: Uuid) -> Result<KodeEtik, LapanganError>;
}

#[derive(Debug, Clone)]
pub struct SetujuiKodeEtikCommand {
    pub pengguna_id: Uuid,
    pub pelaku: Principal,
    pub versi: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Persetujuan {
    pub id: i64,
    pub versi: String,
    pub disetujui_pada: DateTime<Utc>,
}

/// Agree to the version in force. Repeating it answers with the first agreement.
#[async_trait]
pub trait SetujuiKodeEtik: Send + Sync {
    async fn jalankan(&self, cmd: SetujuiKodeEtikCommand) -> Result<Persetujuan, LapanganError>;
}

#[derive(Debug, Clone)]
pub struct UnggahFotoCommand {
    pub entri_id: i64,
    pub petugas_id: Uuid,
    pub pelaku: Principal,
    pub isi: Arc<[u8]>,
    /// Refuse a photo that cannot be opened, and make its thumbnail right away. The web did neither.
    pub wajib_terbaca: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FotoTercatat {
    pub foto: Foto,
    pub penyimpanan: &'static str,
    /// `false` when this photo already was the latest one.
    pub is_baru: bool,
}

/// Attach a photo to a price of the officer. Run it to the end even when the client is gone: stopped halfway it leaves
/// an object that belongs to no price.
#[async_trait]
pub trait UnggahFoto: Send + Sync {
    async fn jalankan(&self, cmd: UnggahFotoCommand) -> Result<FotoTercatat, LapanganError>;
}

#[derive(Debug, Clone)]
pub enum Peminta {
    /// Sees the photos of their own prices.
    Pemilik(Uuid),
    /// Also sees those in the scope of their role.
    Validator(Uuid),
    Akses(AksesFoto),
}

#[derive(Debug, Clone)]
pub struct UnduhFotoQuery {
    pub entri_id: i64,
    pub peminta: Peminta,
    pub ukuran: Ukuran,
    /// Tags of the copies the client has.
    pub sudah_punya: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FotoTerbaca {
    pub mime: String,
    pub tag: String,
    /// `None` when the client already has it.
    pub isi: Option<Vec<u8>>,
}

#[async_trait]
pub trait UnduhFoto: Send + Sync {
    async fn jalankan(&self, query: UnduhFotoQuery) -> Result<FotoTerbaca, LapanganError>;
}

/// The numbers of the caller themselves, whatever their role.
#[derive(Debug, Clone)]
pub struct KinerjaSayaQuery {
    pub petugas_id: Uuid,
    /// `YYYY-MM`; the current month without one.
    pub periode: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KinerjaTerbaca {
    pub periode: Periode,
    pub kinerja: Kinerja,
    pub dihitung_pada: DateTime<Utc>,
}

#[async_trait]
pub trait KinerjaSaya: Send + Sync {
    async fn jalankan(&self, q: KinerjaSayaQuery) -> Result<KinerjaTerbaca, LapanganError>;
}
