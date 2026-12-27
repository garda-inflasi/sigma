//! In-memory ports. Transactions work on a copy that `commit` puts back; they are not isolated from each other.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{CakupanPeran, Principal, RepoError};
use uuid::Uuid;

use crate::application::ports::inbound::EntriTersimpan;
use crate::application::ports::outbound::{
    AcuanKiriman, AsalEntri, DataPeriksa, EntriBaru, EntriBerkunci, EntriDiterima, EntriSaya, EntriTerkunci,
    HargaBaru, HargaQueries, HargaTx, HargaUow, JejakPerubahan, LangkahStatus, RincianEntri, SaringanSaya,
    VersiEntri,
};
use crate::domain::bentrok::{Pembanding, Sampel};
use crate::domain::kiriman::{IsiKiriman, Kiriman, Kualitas};
use crate::domain::penyelesaian::{Catatan, PerubahanLama};
use crate::domain::status::{EntriId, StatusEntri, TugasId};

/// Two points and their distance, to check another implementation of `jarak_meter` against.
#[derive(Debug, Clone, Copy)]
pub struct TitikJarak {
    /// Latitude and longitude in degrees.
    pub dari: (f64, f64),
    pub ke: (f64, f64),
    /// Rounded; whether a point is inside is decided before rounding.
    pub jarak_m: i64,
    pub dalam_400_m: bool,
}

const fn titik(dari: (f64, f64), ke: (f64, f64), jarak_m: i64, dalam_400_m: bool) -> TitikJarak {
    TitikJarak {
        dari,
        ke,
        jarak_m,
        dalam_400_m,
    }
}

/// The points in the OpenAPI description of the reference data.
pub const TITIK_JARAK: [TitikJarak; 6] = [
    titik((5.55, 95.32), (5.55, 95.32), 0, true),
    titik((5.55, 95.32), (5.553597, 95.32), 400, true),
    titik((5.55, 95.32), (5.553598, 95.32), 400, false),
    titik((5.55, 95.32), (5.55, 95.3236), 398, true),
    titik((5.5631, 95.3218), (5.5577, 95.3172), 787, false),
    titik((5.55, 95.32), (5.8942, 95.3192), 38273, false),
];

#[derive(Debug, Clone, PartialEq)]
pub struct EntriMemori {
    pub petugas_id: Uuid,
    pub isi: IsiKiriman,
    pub berkunci: EntriBerkunci,
    pub tugas: Option<TugasId>,
    pub catatan: Option<String>,
    pub perubahan: Option<PerubahanLama>,
}

/// A task that is still open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TugasMemori {
    pub id: TugasId,
    pub petugas_id: Uuid,
    pub pasar_id: String,
    pub komoditas: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Isi {
    /// The only active market and commodity.
    pub acuan: Option<(String, String, AcuanKiriman)>,
    pub kode_etik: Vec<Uuid>,
    pub tugas: Vec<TugasMemori>,
    pub median: (Option<Sampel>, Option<Sampel>),
    pub entri: Vec<EntriMemori>,
    pub audit: Vec<EntriId>,
    /// Conflicts their officer was told about.
    pub diumumkan: Vec<(Uuid, EntriId)>,
    /// Makes [`HargaTx::audit`], the last step before the commit, fail.
    pub audit_gagal: bool,
}

#[derive(Debug, Clone, Default)]
pub struct HargaMemori(Arc<Mutex<Isi>>);

impl HargaMemori {
    pub fn new(isi: Isi) -> Self {
        Self(Arc::new(Mutex::new(isi)))
    }

    pub fn isi(&self) -> MutexGuard<'_, Isi> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct TxMemori {
    asal: HargaMemori,
    isi: Isi,
}

#[async_trait]
impl HargaUow for HargaMemori {
    async fn mulai(&self) -> Result<Box<dyn HargaTx>, RepoError> {
        let isi = self.isi().clone();
        Ok(Box::new(TxMemori {
            asal: self.clone(),
            isi,
        }))
    }
}

impl TxMemori {
    fn entri(&mut self, id: EntriId) -> Result<&mut EntriMemori, RepoError> {
        let ada = self.isi.entri.iter_mut().find(|e| e.berkunci.entri.id == id);
        ada.ok_or_else(|| RepoError::Internal("entri tidak ada".into()))
    }

    fn catat_audit(&mut self, id: EntriId) -> Result<(), RepoError> {
        if self.isi.audit_gagal {
            return Err(RepoError::Unavailable("audit".into()));
        }
        self.isi.audit.push(id);
        Ok(())
    }
}

fn is_sama_tempat(a: &IsiKiriman, b: &IsiKiriman) -> bool {
    (&a.pasar_id, &a.komoditas_kode, a.tipe) == (&b.pasar_id, &b.komoditas_kode, b.tipe)
}

#[async_trait]
impl HargaTx for TxMemori {
    async fn kunci_bentrok(&mut self, _: &IsiKiriman) -> Result<(), RepoError> {
        Ok(())
    }

    async fn entri_berkunci(
        &mut self,
        petugas_id: Uuid,
        kunci: &str,
    ) -> Result<Option<EntriBerkunci>, RepoError> {
        let ada =
            |e: &&EntriMemori| e.petugas_id == petugas_id && e.berkunci.entri.kunci.as_deref() == Some(kunci);
        Ok(self.isi.entri.iter().find(ada).map(|e| e.berkunci.clone()))
    }

    async fn is_kode_etik_disetujui(&mut self, petugas_id: Uuid) -> Result<bool, RepoError> {
        Ok(self.isi.kode_etik.contains(&petugas_id))
    }

    async fn acuan(
        &mut self,
        pasar_id: &str,
        komoditas_kode: &str,
    ) -> Result<Option<AcuanKiriman>, RepoError> {
        let ada = self
            .isi
            .acuan
            .as_ref()
            .filter(|(p, k, _)| p == pasar_id && k == komoditas_kode);
        Ok(ada.map(|(_, _, a)| a.clone()))
    }

    async fn data_periksa(
        &mut self,
        _: &Kiriman,
        _: &str,
        _: Option<EntriId>,
    ) -> Result<DataPeriksa, RepoError> {
        Ok(DataPeriksa::default())
    }

    async fn pembanding(&mut self, isi: &IsiKiriman, petugas_id: Uuid) -> Result<Vec<Pembanding>, RepoError> {
        let cocok = |e: &&EntriMemori| {
            e.petugas_id != petugas_id
                && is_sama_tempat(&e.isi, isi)
                && e.berkunci.entri.status.is_pembanding()
        };
        let baris = self.isi.entri.iter().filter(cocok).map(|e| Pembanding {
            id: e.berkunci.entri.id,
            harga: e.isi.harga.nilai(),
            dicatat_pada: e.isi.dicatat_pada,
            petugas_nama: e.petugas_id.to_string(),
        });
        Ok(baris.collect())
    }

    async fn median(
        &mut self,
        _: &IsiKiriman,
        _: &str,
        _: DateTime<Utc>,
    ) -> Result<(Option<Sampel>, Option<Sampel>), RepoError> {
        Ok(self.isi.median)
    }

    async fn tugas(
        &mut self,
        petugas_id: Uuid,
        isi: &IsiKiriman,
        diminta: Option<TugasId>,
    ) -> Result<Option<TugasId>, RepoError> {
        let cocok = |t: &&TugasMemori| {
            t.petugas_id == petugas_id
                && t.pasar_id == isi.pasar_id
                && t.komoditas.contains(&isi.komoditas_kode)
                && diminta.is_none_or(|d| d == t.id)
        };
        Ok(self.isi.tugas.iter().find(cocok).map(|t| t.id))
    }

    async fn simpan(&mut self, e: &EntriBaru<'_>) -> Result<Option<(EntriId, DateTime<Utc>)>, RepoError> {
        let nomor = i64::try_from(self.isi.entri.len()).unwrap_or(i64::MAX - 1) + 1;
        let id = EntriId::new(nomor).ok_or_else(|| RepoError::Internal("id".into()))?;
        let isi = e.kiriman.isi.clone();
        let entri = EntriTersimpan {
            id,
            kunci: e.kunci.map(Into::into),
            status: e.status,
            versi: 1,
            dalam_geofence: e.cek.dalam_geofence,
            jarak_m: e.cek.flag.jarak_meter,
            diterima_pada: isi.dicatat_pada,
        };
        let berkunci = EntriBerkunci {
            entri,
            isi: Some(isi.clone()),
            konflik: e.cek.flag.konflik.clone(),
        };
        let pada = isi.dicatat_pada;
        self.isi.entri.push(EntriMemori {
            petugas_id: e.petugas_id,
            isi,
            berkunci,
            tugas: None,
            catatan: e.kiriman.catatan.clone(),
            perubahan: None,
        });
        Ok(Some((id, pada)))
    }

    async fn tautkan_tugas(&mut self, tugas: TugasId, entri: EntriId, _: &str) -> Result<(), RepoError> {
        for e in self.isi.entri.iter_mut().filter(|e| e.berkunci.entri.id == entri) {
            e.tugas = Some(tugas);
        }
        Ok(())
    }

    async fn umumkan_konflik(&mut self, petugas_id: Uuid, entri: EntriId) -> Result<(), RepoError> {
        self.isi.diumumkan.push((petugas_id, entri));
        Ok(())
    }

    async fn audit(
        &mut self,
        _: &Principal,
        _: Uuid,
        entri: EntriId,
        _: &IsiKiriman,
        _: StatusEntri,
    ) -> Result<(), RepoError> {
        self.catat_audit(entri)
    }

    async fn kunci_entri(
        &mut self,
        petugas_id: Uuid,
        id: EntriId,
    ) -> Result<Option<EntriTerkunci>, RepoError> {
        let ada = self
            .isi
            .entri
            .iter()
            .find(|e| e.petugas_id == petugas_id && e.berkunci.entri.id == id);
        Ok(ada.map(|e| EntriTerkunci {
            entri: e.berkunci.entri.clone(),
            kiriman: Kiriman {
                isi: e.isi.clone(),
                kualitas: Kualitas::Medium,
                kode_pedagang: None,
                catatan: e.catatan.clone(),
                foto_menyusul: false,
            },
        }))
    }

    async fn perubahan_terakhir(&mut self, _: Uuid, id: EntriId) -> Result<Option<PerubahanLama>, RepoError> {
        Ok(self.entri(id)?.perubahan.clone())
    }

    async fn ubah_harga(&mut self, _: Uuid, id: EntriId, baru: &HargaBaru<'_>) -> Result<i32, RepoError> {
        let e = self.entri(id)?;
        e.isi.harga = baru.harga;
        e.berkunci.konflik = baru.cek.flag.konflik.clone();
        e.berkunci.entri.status = StatusEntri::Diajukan;
        e.berkunci.entri.versi += 1;
        e.perubahan = Some(PerubahanLama {
            versi: e.berkunci.entri.versi,
            harga: baru.harga.nilai(),
            alasan: Some(baru.alasan.as_str().into()),
        });
        Ok(e.berkunci.entri.versi)
    }

    async fn beri_catatan(&mut self, _: Uuid, id: EntriId, catatan: &Catatan) -> Result<i32, RepoError> {
        let e = self.entri(id)?;
        e.catatan = Some(catatan.as_str().into());
        e.berkunci.entri.status = StatusEntri::Diajukan;
        e.berkunci.entri.versi += 1;
        Ok(e.berkunci.entri.versi)
    }

    async fn audit_perubahan(
        &mut self,
        _: &Principal,
        _: Uuid,
        id: EntriId,
        _: &JejakPerubahan<'_>,
    ) -> Result<(), RepoError> {
        self.catat_audit(id)
    }

    async fn commit(self: Box<Self>) -> Result<(), RepoError> {
        *self.asal.isi() = self.isi;
        Ok(())
    }
}

#[async_trait]
impl HargaQueries for HargaMemori {
    async fn milik(&self, s: &SaringanSaya) -> Result<Vec<EntriSaya>, RepoError> {
        let isi = self.isi();
        let mut baris: Vec<EntriSaya> = isi
            .entri
            .iter()
            .filter(|e| e.petugas_id == s.petugas_id && s.status.is_none_or(|x| x == e.berkunci.entri.status))
            .filter(|e| {
                s.rentang
                    .is_none_or(|(a, b)| (a..b).contains(&e.isi.dicatat_pada))
            })
            .filter(|e| {
                s.setelah
                    .is_none_or(|k| (e.isi.dicatat_pada, e.berkunci.entri.id) < k)
            })
            .map(|e| EntriSaya {
                id: e.berkunci.entri.id,
                kunci: e.berkunci.entri.kunci.clone(),
                komoditas_kode: e.isi.komoditas_kode.clone(),
                komoditas_nama: e.isi.komoditas_kode.clone(),
                pasar_id: e.isi.pasar_id.clone(),
                pasar_nama: e.isi.pasar_id.clone(),
                tipe: e.isi.tipe,
                harga: e.isi.harga.nilai(),
                status: e.berkunci.entri.status,
                versi: e.berkunci.entri.versi,
                dicatat_pada: e.isi.dicatat_pada,
                lat: e.isi.lokasi.map(|l| l.lat),
                lng: e.isi.lokasi.map(|l| l.lng),
                dalam_geofence: e.berkunci.entri.dalam_geofence,
                ada_foto: false,
                alasan_penolakan: None,
            })
            .collect();
        baris.sort_by_key(|e| std::cmp::Reverse((e.dicatat_pada, e.id)));
        baris.truncate(usize::try_from(s.limit).unwrap_or(0));
        Ok(baris)
    }

    async fn cakupan(&self, id: Uuid) -> Result<CakupanPeran, RepoError> {
        Ok(CakupanPeran::OwnOnly(id.to_string()))
    }

    async fn is_terlihat(
        &self,
        id: EntriId,
        pemanggil_id: Uuid,
        c: &CakupanPeran,
    ) -> Result<bool, RepoError> {
        let isi = self.isi();
        let e = isi.entri.iter().find(|e| e.berkunci.entri.id == id);
        Ok(e.is_some_and(|e| *c == CakupanPeran::All || e.petugas_id == pemanggil_id))
    }

    async fn rincian(&self, _: EntriId) -> Result<Option<RincianEntri>, RepoError> {
        Ok(None)
    }

    async fn pembanding(&self, _: &RincianEntri) -> Result<Vec<Pembanding>, RepoError> {
        Ok(Vec::new())
    }

    async fn riwayat(&self, _: EntriId) -> Result<Vec<LangkahStatus>, RepoError> {
        Ok(Vec::new())
    }

    async fn versi(&self, _: EntriId) -> Result<Vec<VersiEntri>, RepoError> {
        Ok(Vec::new())
    }

    async fn diterima(&self, petugas_id: Uuid, kunci: &[String]) -> Result<Vec<EntriDiterima>, RepoError> {
        let isi = self.isi();
        let milik = isi.entri.iter().filter(|e| e.petugas_id == petugas_id);
        let ada = milik.filter_map(|e| {
            let entri = &e.berkunci.entri;
            Some(EntriDiterima {
                kunci: entri.kunci.clone().filter(|k| kunci.contains(k))?,
                id: entri.id,
                status: entri.status,
                versi: entri.versi,
                ada_foto: false,
            })
        });
        Ok(ada.collect())
    }

    async fn asal(&self, _: EntriId) -> Result<Option<AsalEntri>, RepoError> {
        Ok(None)
    }
}
