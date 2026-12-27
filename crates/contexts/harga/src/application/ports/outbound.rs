//! What this context needs from storage.
//!
//! Locks are always taken in this order, so that two transactions cannot wait for each other: entry
//! ([`HargaTx::kunci_entri`]), conflict ([`HargaTx::kunci_bentrok`]), task ([`HargaTx::tugas`]), audit.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{CakupanPeran, Principal, RepoError};
use uuid::Uuid;

use super::inbound::EntriTersimpan;
use crate::domain::bentrok::{Pembanding, RincianKonflik, Sampel};
use crate::domain::kiriman::{HargaRupiah, IsiKiriman, Kiriman, SumberLokasi, TipeHarga};
use crate::domain::penyelesaian::{Alasan, Catatan, PerubahanLama};
use crate::domain::perjalanan::Pelaku;
use crate::domain::status::{EntriId, StatusEntri, TugasId};
use crate::domain::validasi::HasilValidasi;

/// Entry that was sent earlier with the same key.
#[derive(Debug, Clone, PartialEq)]
pub struct EntriBerkunci {
    pub entri: EntriTersimpan,
    /// As first sent (version 1): the price itself may have been changed since. `None` when that version is unreadable.
    pub isi: Option<IsiKiriman>,
    pub konflik: Option<RincianKonflik>,
}

/// Active market and commodity.
#[derive(Debug, Clone, PartialEq)]
pub struct AcuanKiriman {
    pub satuan: String,
    pub kabupaten_kode: String,
    pub lat: f64,
    pub lng: f64,
    pub radius_meter: i32,
    pub harga_acuan: i32,
}

/// Data the automatic checks compare with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DataPeriksa {
    pub batas: Option<(i32, i32)>,
    pub histori: Vec<i32>,
    pub duplikat: bool,
}

#[derive(Debug)]
pub struct EntriBaru<'a> {
    pub petugas_id: Uuid,
    pub kunci: Option<&'a str>,
    pub kiriman: &'a Kiriman,
    pub satuan: &'a str,
    pub status: StatusEntri,
    pub cek: &'a HasilValidasi,
    pub perangkat_id: Option<Uuid>,
    pub versi_app: Option<&'a str>,
}

/// Entry held until the end of the transaction, with its current content.
#[derive(Debug, Clone, PartialEq)]
pub struct EntriTerkunci {
    pub entri: EntriTersimpan,
    pub kiriman: Kiriman,
}

#[derive(Debug)]
pub struct HargaBaru<'a> {
    pub dari: StatusEntri,
    pub harga: HargaRupiah,
    pub alasan: &'a Alasan,
    pub cek: &'a HasilValidasi,
}

/// What the audit log says about a change by the officer. The entry is submitted afterwards.
#[derive(Debug)]
pub enum JejakPerubahan<'a> {
    Harga {
        status: StatusEntri,
        dari: HargaRupiah,
        ke: HargaRupiah,
        alasan: &'a Alasan,
    },
    /// Of an entry in conflict.
    Catatan { dari: Option<&'a str>, ke: &'a Catatan },
}

#[async_trait]
pub trait HargaUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn HargaTx>, RepoError>;
}

/// One unit of work; dropping it without [`HargaTx::commit`] undoes everything.
#[async_trait]
pub trait HargaTx: Send {
    /// Until the end of the transaction nobody else can store a price of this market, commodity and type.
    async fn kunci_bentrok(&mut self, isi: &IsiKiriman) -> Result<(), RepoError>;
    async fn entri_berkunci(
        &mut self,
        petugas_id: Uuid,
        kunci: &str,
    ) -> Result<Option<EntriBerkunci>, RepoError>;
    /// Whether this officer agreed to the code of ethics in force; also `true` when there is none.
    async fn is_kode_etik_disetujui(&mut self, petugas_id: Uuid) -> Result<bool, RepoError>;
    async fn acuan(
        &mut self,
        pasar_id: &str,
        komoditas_kode: &str,
    ) -> Result<Option<AcuanKiriman>, RepoError>;
    /// `kecuali` is the entry that is checked, when it is already stored.
    async fn data_periksa(
        &mut self,
        kiriman: &Kiriman,
        kabupaten_kode: &str,
        kecuali: Option<EntriId>,
    ) -> Result<DataPeriksa, RepoError>;
    /// Comparable entries of other officers around the time of this one.
    async fn pembanding(&mut self, isi: &IsiKiriman, petugas_id: Uuid) -> Result<Vec<Pembanding>, RepoError>;
    /// Median of validated prices since `sejak`: in the market, and in its regency.
    async fn median(
        &mut self,
        isi: &IsiKiriman,
        kabupaten_kode: &str,
        sejak: DateTime<Utc>,
    ) -> Result<(Option<Sampel>, Option<Sampel>), RepoError>;
    /// Lock the open task of this officer the entry belongs to: `diminta`, or the most urgent one that fits.
    async fn tugas(
        &mut self,
        petugas_id: Uuid,
        isi: &IsiKiriman,
        diminta: Option<TugasId>,
    ) -> Result<Option<TugasId>, RepoError>;
    /// Store the entry with its first status history. `None` when the key was used in the meantime.
    async fn simpan(&mut self, entri: &EntriBaru<'_>) -> Result<Option<(EntriId, DateTime<Utc>)>, RepoError>;
    /// Tie the entry to the task and count the commodity, once.
    async fn tautkan_tugas(
        &mut self,
        tugas: TugasId,
        entri: EntriId,
        komoditas_kode: &str,
    ) -> Result<(), RepoError>;
    /// Tell the officer about the conflict, also when the answer to this call gets lost.
    async fn umumkan_konflik(&mut self, petugas_id: Uuid, entri: EntriId) -> Result<(), RepoError>;
    async fn audit(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        entri: EntriId,
        isi: &IsiKiriman,
        status: StatusEntri,
    ) -> Result<(), RepoError>;
    /// `None` also when the entry belongs to somebody else.
    async fn kunci_entri(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
    ) -> Result<Option<EntriTerkunci>, RepoError>;
    async fn perubahan_terakhir(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
    ) -> Result<Option<PerubahanLama>, RepoError>;
    /// Submit the entry with another price, as one new version, which is returned. Traces of an earlier validator are
    /// removed and the reason goes to the status history.
    async fn ubah_harga(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
        baru: &HargaBaru<'_>,
    ) -> Result<i32, RepoError>;
    /// Submit an entry in conflict with a note, as one new version, which is returned.
    async fn beri_catatan(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
        catatan: &Catatan,
    ) -> Result<i32, RepoError>;
    async fn audit_perubahan(
        &mut self,
        pelaku: &Principal,
        petugas_id: Uuid,
        id: EntriId,
        jejak: &JejakPerubahan<'_>,
    ) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

/// Row of the history screen.
#[derive(Debug, Clone, PartialEq)]
pub struct EntriSaya {
    pub id: EntriId,
    pub kunci: Option<String>,
    pub komoditas_kode: String,
    pub komoditas_nama: String,
    pub pasar_id: String,
    pub pasar_nama: String,
    pub tipe: TipeHarga,
    pub harga: i32,
    pub status: StatusEntri,
    pub versi: i32,
    pub dicatat_pada: DateTime<Utc>,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
    pub dalam_geofence: bool,
    pub ada_foto: bool,
    pub alasan_penolakan: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SaringanSaya {
    pub petugas_id: Uuid,
    pub status: Option<StatusEntri>,
    /// From, up to but not including.
    pub rentang: Option<(DateTime<Utc>, DateTime<Utc>)>,
    pub setelah: Option<(DateTime<Utc>, EntriId)>,
    pub limit: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RincianEntri {
    pub entri: EntriSaya,
    pub petugas_id: Option<Uuid>,
    pub satuan: String,
    pub akurasi_m: Option<f64>,
    pub sumber_lokasi: Option<SumberLokasi>,
    pub jarak_m: Option<i64>,
    pub catatan: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LangkahStatus {
    pub status: StatusEntri,
    pub waktu: DateTime<Utc>,
    pub pelaku: Pelaku,
    pub alasan: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersiEntri {
    pub versi: i32,
    pub harga: i32,
    pub status: StatusEntri,
    pub aksi: String,
    pub diubah_pada: DateTime<Utc>,
}

/// Where an entry came from. Entries from before the app have no key, device or version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsalEntri {
    pub kunci: Option<String>,
    pub perangkat_id: Option<Uuid>,
    pub versi_app: Option<String>,
    pub dicatat_pada: DateTime<Utc>,
    pub diterima_pada: DateTime<Utc>,
    pub tugas_id: Option<TugasId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntriDiterima {
    pub kunci: String,
    pub id: EntriId,
    pub status: StatusEntri,
    pub versi: i32,
    pub ada_foto: bool,
}

#[async_trait]
pub trait HargaQueries: Send + Sync {
    /// Newest first.
    async fn milik(&self, saringan: &SaringanSaya) -> Result<Vec<EntriSaya>, RepoError>;
    async fn cakupan(&self, pengguna_id: Uuid) -> Result<CakupanPeran, RepoError>;
    /// Whether the entry exists and is in `cakupan` or belongs to the caller. Checked before each of the ones below.
    async fn is_terlihat(
        &self,
        id: EntriId,
        pemanggil_id: Uuid,
        cakupan: &CakupanPeran,
    ) -> Result<bool, RepoError>;
    async fn rincian(&self, id: EntriId) -> Result<Option<RincianEntri>, RepoError>;
    /// Comparable entries of other officers around the time of this one.
    async fn pembanding(&self, entri: &RincianEntri) -> Result<Vec<Pembanding>, RepoError>;
    async fn riwayat(&self, id: EntriId) -> Result<Vec<LangkahStatus>, RepoError>;
    async fn versi(&self, id: EntriId) -> Result<Vec<VersiEntri>, RepoError>;
    /// Entries of this officer with one of these keys.
    async fn diterima(&self, petugas_id: Uuid, kunci: &[String]) -> Result<Vec<EntriDiterima>, RepoError>;
    async fn asal(&self, id: EntriId) -> Result<Option<AsalEntri>, RepoError>;
}
