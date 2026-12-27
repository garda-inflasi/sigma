mod acuan_lapangan;
mod detail_tugas;
mod hapus_foto_lama;
mod jangkauan_tugas;
mod kelola_tugas;
mod kinerja_saya;
mod kode_etik_aktif;
mod selesaikan_tugas;
mod setujui_kode_etik;
mod tugas_saya;
mod unduh_foto;
mod unggah_foto;

use std::fmt;
use std::sync::Arc;

use kernel::Clock;

pub use hapus_foto_lama::{HasilHapusFoto, hapus_foto_lama};

use super::ports::inbound::{
    AcuanLapangan, BuatTugas, DetailTugas, JangkauanTugas, KinerjaSaya, KodeEtikAktif, PenerimaTugas,
    SelesaikanTugas, SetujuiKodeEtik, TugasSaya, UbahTugas, UnduhFoto, UnggahFoto,
};
use super::ports::outbound::{
    AcuanQueries, CacheAcuan, FotoQueries, FotoUow, KelolaTugasUow, KinerjaQueries, KodeEtikQueries,
    KodeEtikUow, PenerimaQueries, PengolahGambar, PenyimpananFoto, TugasQueries, TugasUow,
};

#[derive(Clone)]
pub struct LapanganDeps {
    pub tugas: Arc<dyn TugasQueries>,
    pub uow: Arc<dyn TugasUow>,
    pub kelola: Arc<dyn KelolaTugasUow>,
    pub penerima: Arc<dyn PenerimaQueries>,
    pub kinerja: Arc<dyn KinerjaQueries>,
    pub acuan: Arc<dyn AcuanQueries>,
    pub kode_etik: Arc<dyn KodeEtikQueries>,
    pub kode_etik_uow: Arc<dyn KodeEtikUow>,
    pub foto: Arc<dyn FotoQueries>,
    pub foto_uow: Arc<dyn FotoUow>,
    pub penyimpanan: Arc<dyn PenyimpananFoto>,
    pub gambar: Arc<dyn PengolahGambar>,
    pub cache: Option<Arc<dyn CacheAcuan>>,
    pub clock: Arc<dyn Clock>,
}

impl fmt::Debug for LapanganDeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LapanganDeps")
    }
}

#[derive(Clone)]
pub struct LapanganUseCases {
    pub acuan: Arc<dyn AcuanLapangan>,
    pub tugas_saya: Arc<dyn TugasSaya>,
    pub detail_tugas: Arc<dyn DetailTugas>,
    pub selesaikan_tugas: Arc<dyn SelesaikanTugas>,
    pub buat_tugas: Arc<dyn BuatTugas>,
    pub ubah_tugas: Arc<dyn UbahTugas>,
    pub penerima_tugas: Arc<dyn PenerimaTugas>,
    pub jangkauan_tugas: Arc<dyn JangkauanTugas>,
    pub kinerja_saya: Arc<dyn KinerjaSaya>,
    pub kode_etik_aktif: Arc<dyn KodeEtikAktif>,
    pub setujui_kode_etik: Arc<dyn SetujuiKodeEtik>,
    pub unggah_foto: Arc<dyn UnggahFoto>,
    pub unduh_foto: Arc<dyn UnduhFoto>,
}

impl fmt::Debug for LapanganUseCases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LapanganUseCases")
    }
}

pub fn build(deps: LapanganDeps) -> LapanganUseCases {
    let LapanganDeps {
        tugas,
        uow,
        kelola,
        penerima,
        kinerja,
        acuan,
        kode_etik,
        kode_etik_uow,
        foto,
        foto_uow,
        penyimpanan,
        gambar,
        cache,
        clock,
    } = deps;
    LapanganUseCases {
        acuan: Arc::new(acuan_lapangan::AcuanLapanganService {
            queries: acuan,
            cache,
            clock: clock.clone(),
        }),
        tugas_saya: Arc::new(tugas_saya::TugasSayaService {
            queries: tugas.clone(),
            clock: clock.clone(),
        }),
        detail_tugas: Arc::new(detail_tugas::DetailTugasService {
            queries: tugas.clone(),
            clock: clock.clone(),
        }),
        kinerja_saya: Arc::new(kinerja_saya::KinerjaSayaService {
            queries: kinerja,
            clock: clock.clone(),
        }),
        buat_tugas: Arc::new(kelola_tugas::BuatTugasService {
            uow: kelola.clone(),
            clock: clock.clone(),
        }),
        ubah_tugas: Arc::new(kelola_tugas::UbahTugasService {
            uow: kelola,
            clock: clock.clone(),
        }),
        penerima_tugas: Arc::new(kelola_tugas::PenerimaTugasService { queries: penerima }),
        selesaikan_tugas: Arc::new(selesaikan_tugas::SelesaikanTugasService { uow, clock }),
        jangkauan_tugas: Arc::new(jangkauan_tugas::JangkauanTugasService { queries: tugas }),
        kode_etik_aktif: Arc::new(kode_etik_aktif::KodeEtikAktifService { queries: kode_etik }),
        setujui_kode_etik: Arc::new(setujui_kode_etik::SetujuiKodeEtikService { uow: kode_etik_uow }),
        unggah_foto: Arc::new(unggah_foto::UnggahFotoService {
            queries: foto.clone(),
            uow: foto_uow,
            penyimpanan: penyimpanan.clone(),
            gambar: gambar.clone(),
        }),
        unduh_foto: Arc::new(unduh_foto::UnduhFotoService {
            queries: foto,
            penyimpanan,
            gambar,
        }),
    }
}
