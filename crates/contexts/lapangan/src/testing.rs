//! In-memory ports. Transactions work on a copy that `commit` puts back; they are not isolated from each other.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{CakupanPeran, Principal, RepoError};
use uuid::Uuid;

use crate::application::ports::inbound::Persetujuan;
use crate::application::ports::outbound::{
    AcuanQueries, FotoBaru, FotoQueries, FotoTx, FotoUow, KelolaTugasTx, KelolaTugasUow, KinerjaQueries,
    KodeEtikQueries, KodeEtikTx, KodeEtikUow, Penerima, PenerimaQueries, PengolahGambar, PenyimpananFoto,
    RincianKomoditas, RujukanTugas, TugasQueries, TugasTerkunci, TugasTersimpan, TugasTx, TugasUow,
};
use crate::domain::acuan::BahanAcuan;
use crate::domain::foto::{AksesFoto, EntriFoto, Foto};
use crate::domain::kinerja::HitunganKinerja;
use crate::domain::kode_etik::KodeEtik;
use crate::domain::tugas::{Cakupan, RencanaTugas, StatusTugas, Tugas, TugasId};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TugasMemori {
    pub petugas_id: Uuid,
    pub kabupaten_kode: String,
    pub tugas: Tugas,
}

impl TugasMemori {
    /// Open task without commodities, due at the end of time.
    ///
    /// # Panics
    /// When `id` is not positive.
    pub fn baru(id: i64, petugas_id: Uuid, jumlah_selesai: i32, target: i32) -> Self {
        let Some(id) = TugasId::new(id) else {
            panic!("id tugas harus positif")
        };
        let tugas = Tugas {
            id,
            kode: None,
            judul: "Uji".into(),
            pasar_id: "PSR".into(),
            pasar_nama: "Pasar".into(),
            petugas_id,
            komoditas: vec![],
            tipe: "KONSUMEN".into(),
            tenggat: DateTime::<Utc>::MAX_UTC,
            target,
            jumlah_selesai,
            tersimpan: StatusTugas::Belum,
        };
        Self {
            petugas_id,
            kabupaten_kode: "1171".into(),
            tugas,
        }
    }

    fn is_dalam(&self, c: &Cakupan) -> bool {
        c.semua
            || c.kabupaten_kode.as_deref() == Some(self.kabupaten_kode.as_str())
            || c.pemilik_id == Some(self.petugas_id)
    }
}

/// What goes wrong while a photo is uploaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gagal {
    Simpan,
    Catat,
    /// The commit succeeds, but the answer to it is lost.
    JawabanCommit,
    CatatLaluMati,
    BasisData,
}

#[derive(Debug, Clone, Default)]
pub struct Isi {
    pub tugas: Vec<TugasMemori>,
    pub acuan: BahanAcuan,
    /// Version in force.
    pub kode_etik: Option<String>,
    pub persetujuan: Vec<(Uuid, Persetujuan)>,
    /// Owner, status and photos of an entry in regency 1171, by its id.
    pub entri_foto: HashMap<i64, (Uuid, String, Vec<Foto>)>,
    pub objek: HashMap<String, Vec<u8>>,
    pub gagal: Option<Gagal>,
    pub penerima: Vec<Penerima>,
    /// Officers told about a new task.
    pub diumumkan: Vec<(Uuid, TugasId)>,
    /// Number of audit rows.
    pub audit: usize,
}

#[derive(Debug, Clone, Default)]
pub struct LapanganMemori(Arc<Mutex<Isi>>);

impl LapanganMemori {
    pub fn new(tugas: Vec<TugasMemori>) -> Self {
        Self(Arc::new(Mutex::new(Isi {
            tugas,
            ..Isi::default()
        })))
    }

    pub fn isi(&self) -> MutexGuard<'_, Isi> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn dalam(&self, c: &Cakupan) -> Vec<Tugas> {
        self.isi()
            .tugas
            .iter()
            .filter(|t| t.is_dalam(c))
            .map(|t| t.tugas.clone())
            .collect()
    }
}

#[async_trait]
impl TugasQueries for LapanganMemori {
    async fn daftar(&self, cakupan: &Cakupan) -> Result<Vec<Tugas>, RepoError> {
        let mut semua = self.dalam(cakupan);
        semua.sort_by_key(|t| (t.tersimpan == StatusTugas::Selesai, t.tenggat, t.id));
        Ok(semua)
    }

    async fn detail(
        &self,
        rujukan: &RujukanTugas,
        cakupan: &Cakupan,
    ) -> Result<Option<(Tugas, Vec<RincianKomoditas>)>, RepoError> {
        let cocok = |t: &Tugas| match rujukan {
            RujukanTugas::Id(id) => t.id == *id,
            RujukanTugas::Kode(kode) => t.kode.as_ref() == Some(kode),
        };
        Ok(self.dalam(cakupan).into_iter().find(cocok).map(|t| (t, vec![])))
    }

    async fn jumlah(&self, ids: &[TugasId], cakupan: &Cakupan) -> Result<usize, RepoError> {
        Ok(self.dalam(cakupan).iter().filter(|t| ids.contains(&t.id)).count())
    }
}

#[async_trait]
impl KinerjaQueries for LapanganMemori {
    async fn hitung(
        &self,
        _: Uuid,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
    ) -> Result<HitunganKinerja, RepoError> {
        Ok(HitunganKinerja::default())
    }
}

#[async_trait]
impl AcuanQueries for LapanganMemori {
    async fn bahan(&self, _: DateTime<Utc>, _: i64) -> Result<BahanAcuan, RepoError> {
        Ok(self.isi().acuan.clone())
    }
}

struct TxMemori {
    asal: LapanganMemori,
    isi: Isi,
}

#[async_trait]
impl TugasUow for LapanganMemori {
    async fn mulai(&self) -> Result<Box<dyn TugasTx>, RepoError> {
        let isi = self.isi().clone();
        Ok(Box::new(TxMemori {
            asal: self.clone(),
            isi,
        }))
    }
}

#[async_trait]
impl TugasTx for TxMemori {
    async fn kunci(&mut self, ids: &[TugasId], cakupan: &Cakupan) -> Result<Vec<TugasTerkunci>, RepoError> {
        let ada = self
            .isi
            .tugas
            .iter()
            .filter(|t| ids.contains(&t.tugas.id) && t.is_dalam(cakupan));
        Ok(ada
            .map(|t| TugasTerkunci {
                id: t.tugas.id,
                is_selesai: t.tugas.tersimpan == StatusTugas::Selesai,
                jumlah_selesai: t.tugas.jumlah_selesai,
                target: t.tugas.target,
            })
            .collect())
    }

    async fn selesaikan(&mut self, ids: &[TugasId], _: DateTime<Utc>) -> Result<(), RepoError> {
        for t in self.isi.tugas.iter_mut().filter(|t| ids.contains(&t.tugas.id)) {
            t.tugas.tersimpan = StatusTugas::Selesai;
        }
        Ok(())
    }

    async fn audit(&mut self, _: &Principal, _: Uuid, _: &[TugasId], _: usize) -> Result<(), RepoError> {
        self.isi.audit += 1;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        *self.asal.isi() = self.isi;
        Ok(())
    }
}

#[async_trait]
impl KodeEtikQueries for LapanganMemori {
    async fn aktif(&self, pengguna_id: Uuid) -> Result<Option<KodeEtik>, RepoError> {
        let isi = self.isi();
        let Some(versi) = isi.kode_etik.clone() else {
            return Ok(None);
        };
        let setuju = isi
            .persetujuan
            .iter()
            .find(|(u, p)| *u == pengguna_id && p.versi == versi);
        Ok(Some(KodeEtik {
            judul: versi.clone(),
            isi: String::new(),
            disetujui_pada: setuju.map(|(_, p)| p.disetujui_pada),
            versi,
        }))
    }
}

#[async_trait]
impl KodeEtikUow for LapanganMemori {
    async fn mulai(&self) -> Result<Box<dyn KodeEtikTx>, RepoError> {
        let isi = self.isi().clone();
        Ok(Box::new(TxMemori {
            asal: self.clone(),
            isi,
        }))
    }
}

#[async_trait]
impl KodeEtikTx for TxMemori {
    async fn versi_aktif(&mut self) -> Result<Option<String>, RepoError> {
        Ok(self.isi.kode_etik.clone())
    }

    async fn setujui(&mut self, pengguna_id: Uuid, versi: &str) -> Result<(Persetujuan, bool), RepoError> {
        let semua = &mut self.isi.persetujuan;
        if let Some((_, ada)) = semua.iter().find(|(u, p)| *u == pengguna_id && p.versi == versi) {
            return Ok((ada.clone(), false));
        }
        let baru = Persetujuan {
            id: i64::try_from(semua.len()).unwrap_or(i64::MAX - 1) + 1,
            versi: versi.into(),
            disetujui_pada: DateTime::UNIX_EPOCH,
        };
        semua.push((pengguna_id, baru.clone()));
        Ok((baru, true))
    }

    async fn audit(&mut self, _: &Principal, _: Uuid, _: &Persetujuan) -> Result<(), RepoError> {
        self.isi.audit += 1;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        *self.asal.isi() = self.isi;
        Ok(())
    }
}

fn mati() -> RepoError {
    RepoError::Unavailable("uji".into())
}

fn entri_foto(isi: &Isi, entri_id: i64, petugas_id: Uuid) -> Option<EntriFoto> {
    let (_, status, foto) = isi.entri_foto.get(&entri_id).filter(|e| e.0 == petugas_id)?;
    Some(EntriFoto {
        status: status.clone(),
        terakhir: foto.last().cloned(),
    })
}

#[async_trait]
impl FotoQueries for LapanganMemori {
    async fn entri(&self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError> {
        let isi = self.isi();
        if isi.gagal == Some(Gagal::BasisData) {
            return Err(mati());
        }
        Ok(entri_foto(&isi, entri_id, petugas_id))
    }

    async fn foto(&self, entri_id: i64, akses: &AksesFoto) -> Result<Option<Foto>, RepoError> {
        let isi = self.isi();
        let is_boleh = |pemilik: Uuid| {
            akses.semua || akses.kabupaten_kode.as_deref() == Some("1171") || akses.pemilik_id == pemilik
        };
        let entri = isi.entri_foto.get(&entri_id).filter(|e| is_boleh(e.0));
        Ok(entri.and_then(|e| e.2.last().cloned()))
    }

    async fn cakupan(&self, pengguna_id: Uuid) -> Result<CakupanPeran, RepoError> {
        Ok(CakupanPeran::OwnOnly(pengguna_id.to_string()))
    }
}

#[async_trait]
impl PenyimpananFoto for LapanganMemori {
    async fn simpan(&self, kunci: &str, isi: Arc<[u8]>) -> Result<(), RepoError> {
        let mut m = self.isi();
        if m.gagal == Some(Gagal::Simpan) {
            return Err(mati());
        }
        m.objek.insert(kunci.into(), isi.to_vec());
        Ok(())
    }

    async fn ambil(&self, kunci: &str) -> Result<Option<Vec<u8>>, RepoError> {
        Ok(self.isi().objek.get(kunci).cloned())
    }

    async fn hapus(&self, kunci: &str) -> Result<(), RepoError> {
        self.isi().objek.remove(kunci);
        Ok(())
    }

    fn nama(&self) -> &'static str {
        "memori"
    }
}

/// A photo that ends in zero cannot be opened.
#[async_trait]
impl PengolahGambar for LapanganMemori {
    async fn thumbnail(&self, foto: Arc<[u8]>) -> Result<Option<Vec<u8>>, RepoError> {
        Ok((foto.last() != Some(&0)).then(|| vec![1]))
    }
}

#[async_trait]
impl FotoUow for LapanganMemori {
    async fn mulai(&self) -> Result<Box<dyn FotoTx>, RepoError> {
        let mut isi = self.isi();
        match isi.gagal {
            Some(Gagal::Catat) => return Err(mati()),
            Some(Gagal::CatatLaluMati) => {
                isi.gagal = Some(Gagal::BasisData);
                return Err(mati());
            }
            _ => {}
        }
        Ok(Box::new(TxMemori {
            asal: self.clone(),
            isi: isi.clone(),
        }))
    }
}

#[async_trait]
impl FotoTx for TxMemori {
    async fn kunci_entri(&mut self, entri_id: i64, petugas_id: Uuid) -> Result<Option<EntriFoto>, RepoError> {
        Ok(entri_foto(&self.isi, entri_id, petugas_id))
    }

    async fn tambah(&mut self, entri_id: i64, foto: &FotoBaru) -> Result<i64, RepoError> {
        let Some((_, _, semua)) = self.isi.entri_foto.get_mut(&entri_id) else {
            return Err(RepoError::Internal("entri tidak ada".into()));
        };
        let id = i64::try_from(semua.len()).unwrap_or(i64::MAX - 1) + 1;
        semua.push(Foto {
            id,
            kunci: foto.kunci.clone(),
            mime: foto.mime.into(),
            checksum: foto.checksum.clone(),
        });
        Ok(id)
    }

    async fn audit(&mut self, _: &Principal, _: Uuid, _: i64, _: i64, _: &FotoBaru) -> Result<(), RepoError> {
        self.isi.audit += 1;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        let is_hilang = self.isi.gagal == Some(Gagal::JawabanCommit);
        *self.asal.isi() = self.isi;
        if is_hilang { Err(mati()) } else { Ok(()) }
    }
}

#[async_trait]
impl PenerimaQueries for LapanganMemori {
    async fn penerima(&self, kabupaten_kode: Option<&str>) -> Result<Vec<Penerima>, RepoError> {
        let mut semua = self.isi().penerima.clone();
        semua.retain(|p| kabupaten_kode.is_none() || p.kabupaten_kode.as_deref() == kabupaten_kode);
        Ok(semua)
    }
}

struct KelolaTx {
    asal: LapanganMemori,
    isi: Isi,
}

#[async_trait]
impl KelolaTugasUow for LapanganMemori {
    async fn mulai(&self) -> Result<Box<dyn KelolaTugasTx>, RepoError> {
        let isi = self.isi().clone();
        Ok(Box::new(KelolaTx {
            asal: self.clone(),
            isi,
        }))
    }
}

/// Market `PSR` lies in 1171 and `JAUH` in 1172; commodity `MATI` is not active.
#[async_trait]
impl KelolaTugasTx for KelolaTx {
    async fn kabupaten_pasar(&mut self, pasar_id: &str) -> Result<Option<String>, RepoError> {
        Ok(match pasar_id {
            "PSR" => Some("1171".into()),
            "JAUH" => Some("1172".into()),
            _ => None,
        })
    }

    async fn komoditas_aktif(&mut self, kode: &[String]) -> Result<Vec<String>, RepoError> {
        Ok(kode.iter().filter(|k| *k != "MATI").cloned().collect())
    }

    async fn penerima(&mut self, ids: &[Uuid], kabupaten_kode: Option<&str>) -> Result<Vec<Uuid>, RepoError> {
        let semua = self.isi.penerima.iter();
        Ok(semua
            .filter(|p| kabupaten_kode.is_none() || p.kabupaten_kode.as_deref() == kabupaten_kode)
            .map(|p| p.id)
            .filter(|id| ids.contains(id))
            .collect())
    }

    async fn kunci(&mut self, id: TugasId, cakupan: &Cakupan) -> Result<Option<TugasTersimpan>, RepoError> {
        let ada = self
            .isi
            .tugas
            .iter()
            .find(|t| t.tugas.id == id && t.is_dalam(cakupan));
        Ok(ada.map(|t| TugasTersimpan {
            id,
            petugas_id: t.petugas_id,
            rencana: RencanaTugas {
                judul: t.tugas.judul.clone(),
                pasar_id: t.tugas.pasar_id.clone(),
                komoditas: t.tugas.komoditas.clone(),
                tipe: t.tugas.tipe.clone(),
                tenggat: t.tugas.tenggat,
            },
            is_selesai: t.tugas.tersimpan == StatusTugas::Selesai,
            is_terisi: t.tugas.jumlah_selesai > 0,
        }))
    }

    async fn buat(
        &mut self,
        r: &RencanaTugas,
        petugas_ids: &[Uuid],
        _: Uuid,
    ) -> Result<Vec<(TugasId, Uuid)>, RepoError> {
        let mut dibuat = vec![];
        for &petugas_id in petugas_ids {
            let sama = |t: &TugasMemori| t.petugas_id == petugas_id && t.tugas.judul == r.judul;
            if self.isi.tugas.iter().any(sama) {
                continue;
            }
            let id = i64::try_from(self.isi.tugas.len()).unwrap_or(i64::MAX - 1) + 1;
            let mut t = TugasMemori::baru(id, petugas_id, 0, r.target());
            t.tugas.judul.clone_from(&r.judul);
            t.tugas.pasar_id.clone_from(&r.pasar_id);
            t.tugas.komoditas.clone_from(&r.komoditas);
            t.tugas.tenggat = r.tenggat;
            dibuat.push((t.tugas.id, petugas_id));
            self.isi.tugas.push(t);
        }
        Ok(dibuat)
    }

    async fn ubah(&mut self, id: TugasId, r: &RencanaTugas, petugas_id: Uuid) -> Result<(), RepoError> {
        for t in self.isi.tugas.iter_mut().filter(|t| t.tugas.id == id) {
            t.petugas_id = petugas_id;
            t.tugas.judul.clone_from(&r.judul);
            t.tugas.pasar_id.clone_from(&r.pasar_id);
            t.tugas.komoditas.clone_from(&r.komoditas);
            t.tugas.target = r.target();
            t.tugas.tenggat = r.tenggat;
        }
        Ok(())
    }

    async fn umumkan(&mut self, petugas_id: Uuid, id: TugasId) -> Result<(), RepoError> {
        self.isi.diumumkan.push((petugas_id, id));
        Ok(())
    }

    async fn audit_buat(
        &mut self,
        _: &Principal,
        _: Uuid,
        _: &RencanaTugas,
        _: &[(TugasId, Uuid)],
    ) -> Result<(), RepoError> {
        self.isi.audit += 1;
        Ok(())
    }

    async fn audit_ubah(
        &mut self,
        _: &Principal,
        _: Uuid,
        _: &TugasTersimpan,
        _: &RencanaTugas,
        _: Uuid,
    ) -> Result<(), RepoError> {
        self.isi.audit += 1;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        *self.asal.isi() = self.isi;
        Ok(())
    }
}
