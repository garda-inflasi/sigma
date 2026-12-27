//! What this context needs from storage.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{CakupanPeran, Principal, RepoError};
use uuid::Uuid;

use super::inbound::Persetujuan;
use crate::domain::acuan::{Acuan, BahanAcuan};
use crate::domain::foto::{AksesFoto, EntriFoto, Foto};
use crate::domain::kinerja::HitunganKinerja;
use crate::domain::kode_etik::KodeEtik;
use crate::domain::tugas::{Cakupan, RencanaTugas, Tugas, TugasId};

/// One commodity of a task with the newest price recorded for it, whatever became of that price.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RincianKomoditas {
    pub kode: String,
    pub nama: String,
    pub satuan: String,
    pub harga: Option<HargaTugas>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HargaTugas {
    pub id: i64,
    /// Status as the `harga` context names it.
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RujukanTugas {
    Id(TugasId),
    Kode(String),
}

#[async_trait]
pub trait TugasQueries: Send + Sync {
    /// Finished tasks last, then by deadline.
    async fn daftar(&self, cakupan: &Cakupan) -> Result<Vec<Tugas>, RepoError>;
    /// `None` also when the task lies outside the scope.
    async fn detail(
        &self,
        rujukan: &RujukanTugas,
        cakupan: &Cakupan,
    ) -> Result<Option<(Tugas, Vec<RincianKomoditas>)>, RepoError>;
    async fn jumlah(&self, ids: &[TugasId], cakupan: &Cakupan) -> Result<usize, RepoError>;
}

#[async_trait]
pub trait KinerjaQueries: Send + Sync {
    async fn hitung(
        &self,
        petugas_id: Uuid,
        dari: DateTime<Utc>,
        sebelum: DateTime<Utc>,
    ) -> Result<HitunganKinerja, RepoError>;
}

#[async_trait]
pub trait AcuanQueries: Send + Sync {
    /// Medians count validated prices since `sejak` and are left out below `min_sampel` prices.
    async fn bahan(&self, sejak: DateTime<Utc>, min_sampel: i64) -> Result<BahanAcuan, RepoError>;
}

/// Short-lived copy of the reference data. It never fails: without a usable copy the data is read again.
#[async_trait]
pub trait CacheAcuan: Send + Sync {
    async fn ambil(&self) -> Option<Acuan>;
    async fn simpan(&self, acuan: &Acuan);
}

/// Row held until the end of the transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TugasTerkunci {
    pub id: TugasId,
    pub is_selesai: bool,
    pub jumlah_selesai: i32,
    pub target: i32,
}

#[async_trait]
pub trait TugasUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn TugasTx>, RepoError>;
}

/// One unit of work; dropping it without [`TugasTx::commit`] undoes everything. Tasks are locked before the audit log.
#[async_trait]
pub trait TugasTx: Send {
    /// Lock the tasks among `ids` that lie in the scope.
    async fn kunci(&mut self, ids: &[TugasId], cakupan: &Cakupan) -> Result<Vec<TugasTerkunci>, RepoError>;
    async fn selesaikan(&mut self, ids: &[TugasId], pada: DateTime<Utc>) -> Result<(), RepoError>;
    async fn audit(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        selesai: &[TugasId],
        dilewati: usize,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

/// An active account that may record prices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Penerima {
    pub id: Uuid,
    pub nama: String,
    pub kabupaten_kode: Option<String>,
}

/// Row held until the end of the transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TugasTersimpan {
    pub id: TugasId,
    pub petugas_id: Uuid,
    pub rencana: RencanaTugas,
    pub is_selesai: bool,
    /// A price was recorded for it.
    pub is_terisi: bool,
}

#[async_trait]
pub trait PenerimaQueries: Send + Sync {
    /// By name; only those of `kabupaten_kode` when given.
    async fn penerima(&self, kabupaten_kode: Option<&str>) -> Result<Vec<Penerima>, RepoError>;
}

#[async_trait]
pub trait KelolaTugasUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn KelolaTugasTx>, RepoError>;
}

/// One unit of work; dropping it without [`KelolaTugasTx::commit`] undoes everything. The event of a new task is written
/// with the task. The task is locked before the audit log.
#[async_trait]
pub trait KelolaTugasTx: Send {
    /// Regency of an active market.
    async fn kabupaten_pasar(&mut self, pasar_id: &str) -> Result<Option<String>, RepoError>;
    /// Those of `kode` that are active.
    async fn komoditas_aktif(&mut self, kode: &[String]) -> Result<Vec<String>, RepoError>;
    /// Those of `ids` that are [`Penerima`], only from `kabupaten_kode` when given.
    async fn penerima(&mut self, ids: &[Uuid], kabupaten_kode: Option<&str>) -> Result<Vec<Uuid>, RepoError>;
    async fn kunci(&mut self, id: TugasId, cakupan: &Cakupan) -> Result<Option<TugasTersimpan>, RepoError>;
    /// One task per officer, except for those who have the same one open.
    async fn buat(
        &mut self,
        rencana: &RencanaTugas,
        petugas_ids: &[Uuid],
        oleh: Uuid,
    ) -> Result<Vec<(TugasId, Uuid)>, RepoError>;
    async fn ubah(&mut self, id: TugasId, rencana: &RencanaTugas, petugas_id: Uuid) -> Result<(), RepoError>;
    async fn umumkan(&mut self, petugas_id: Uuid, id: TugasId) -> Result<(), RepoError>;
    async fn audit_buat(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        rencana: &RencanaTugas,
        dibuat: &[(TugasId, Uuid)],
    ) -> Result<(), RepoError>;
    async fn audit_ubah(
        &mut self,
        pelaku: &Principal,
        aktor_id: Uuid,
        sebelum: &TugasTersimpan,
        rencana: &RencanaTugas,
        petugas_id: Uuid,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

#[async_trait]
pub trait KodeEtikQueries: Send + Sync {
    async fn aktif(&self, pengguna_id: Uuid) -> Result<Option<KodeEtik>, RepoError>;
}

#[async_trait]
pub trait KodeEtikUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn KodeEtikTx>, RepoError>;
}

/// One unit of work; dropping it without [`KodeEtikTx::commit`] undoes everything.
#[async_trait]
pub trait KodeEtikTx: Send {
    /// The version in force, which stays in force until the end of the transaction.
    async fn versi_aktif(&mut self) -> Result<Option<String>, RepoError>;
    /// The agreement, and whether it is new.
    async fn setujui(&mut self, pengguna_id: Uuid, versi: &str) -> Result<(Persetujuan, bool), RepoError>;
    async fn audit(
        &mut self,
        pelaku: &Principal,
        pengguna_id: Uuid,
        persetujuan: &Persetujuan,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

/// Files of the photos. A missing file is an answer, not a failure.
#[async_trait]
pub trait PenyimpananFoto: Send + Sync {
    async fn simpan(&self, kunci: &str, isi: Arc<[u8]>) -> Result<(), RepoError>;
    async fn ambil(&self, kunci: &str) -> Result<Option<Vec<u8>>, RepoError>;
    /// Also `Ok` when it was not there.
    async fn hapus(&self, kunci: &str) -> Result<(), RepoError>;
    fn nama(&self) -> &'static str;
}

#[async_trait]
pub trait PengolahGambar: Send + Sync {
    /// Small JPEG without metadata; `None` when the photo cannot be opened or is too large to open safely.
    async fn thumbnail(&self, foto: Arc<[u8]>) -> Result<Option<Vec<u8>>, RepoError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FotoBaru {
    pub kunci: String,
    pub mime: &'static str,
    pub ukuran: usize,
    pub checksum: String,
}

#[async_trait]
pub trait FotoQueries: Send + Sync {
    /// `None` also when the entry belongs to somebody else.
    async fn entri(&self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError>;
    /// Latest photo of an entry the caller may open.
    async fn foto(&self, entri_id: i64, akses: &AksesFoto) -> Result<Option<Foto>, RepoError>;
    async fn cakupan(&self, pengguna_id: Uuid) -> Result<CakupanPeran, RepoError>;
}

/// Photos by age, for the job that removes old ones.
#[async_trait]
pub trait FotoLama: Send + Sync {
    /// Record and storage name of photos older than `sebelum`, by record, after record `setelah`. Not those of a price
    /// that still waits for a decision: its evidence is needed.
    async fn sebelum(
        &self,
        sebelum: DateTime<Utc>,
        setelah: i64,
        batas: i64,
    ) -> Result<Vec<(i64, String)>, RepoError>;
    /// Remove the records of photos that are gone from the storage, with one line in the audit log.
    async fn lupakan(&self, ids: &[i64], sebelum: DateTime<Utc>) -> Result<(), RepoError>;
}

#[async_trait]
pub trait FotoUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn FotoTx>, RepoError>;
}

/// One unit of work; dropping it without [`FotoTx::commit`] undoes everything. The entry is locked before the audit log.
#[async_trait]
pub trait FotoTx: Send {
    async fn kunci_entri(&mut self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError>;
    async fn tambah(&mut self, entri_id: i64, foto: &FotoBaru) -> Result<i64, RepoError>;
    async fn audit(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        entri_id: i64,
        foto_id: i64,
        foto: &FotoBaru,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}
