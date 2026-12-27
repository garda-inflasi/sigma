mod catatan_konflik;
mod cek_kiriman;
mod harga_saya;
mod kirim_banyak;
mod kirim_harga;
mod periksa;
mod rincian_harga;
mod ubah_harga;

use std::fmt;
use std::sync::Arc;

use kernel::Clock;

use super::ports::inbound::{
    AsalHarga, CatatanKonflik, CekKiriman, DetailHarga, HargaSaya, KirimBanyakHarga, KirimHarga,
    RiwayatHarga, UbahHarga, VersiHarga,
};
use super::ports::outbound::{HargaQueries, HargaUow};

pub type BungkusKirim = fn(Arc<dyn KirimHarga>) -> Arc<dyn KirimHarga>;

#[derive(Clone)]
pub struct HargaDeps {
    pub uow: Arc<dyn HargaUow>,
    pub queries: Arc<dyn HargaQueries>,
    pub clock: Arc<dyn Clock>,
    /// Puts a time limit on one price of a queue, which the runtime has to do.
    pub batasi: Option<BungkusKirim>,
}

impl fmt::Debug for HargaDeps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HargaDeps")
    }
}

#[derive(Clone)]
pub struct HargaUseCases {
    pub kirim: Arc<dyn KirimHarga>,
    pub saya: Arc<dyn HargaSaya>,
    pub ubah: Arc<dyn UbahHarga>,
    pub catatan: Arc<dyn CatatanKonflik>,
    pub detail: Arc<dyn DetailHarga>,
    pub riwayat: Arc<dyn RiwayatHarga>,
    pub versi: Arc<dyn VersiHarga>,
    pub asal: Arc<dyn AsalHarga>,
    pub banyak: Arc<dyn KirimBanyakHarga>,
    pub cek: Arc<dyn CekKiriman>,
}

impl fmt::Debug for HargaUseCases {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HargaUseCases")
    }
}

pub fn build(deps: HargaDeps) -> HargaUseCases {
    let rincian = Arc::new(rincian_harga::RincianHargaService {
        queries: Arc::clone(&deps.queries),
    });
    let kirim: Arc<dyn KirimHarga> = Arc::new(kirim_harga::KirimHargaService {
        uow: deps.uow.clone(),
        clock: deps.clock.clone(),
    });
    let banyak = Arc::new(kirim_banyak::KirimBanyakHargaService {
        kirim: match deps.batasi {
            Some(batasi) => batasi(kirim.clone()),
            None => kirim.clone(),
        },
        clock: deps.clock.clone(),
    });
    let cek = Arc::new(cek_kiriman::CekKirimanService {
        queries: Arc::clone(&deps.queries),
    });
    HargaUseCases {
        kirim,
        saya: Arc::new(harga_saya::HargaSayaService {
            queries: deps.queries,
        }),
        ubah: Arc::new(ubah_harga::UbahHargaService {
            uow: deps.uow.clone(),
            clock: deps.clock,
        }),
        catatan: Arc::new(catatan_konflik::CatatanKonflikService { uow: deps.uow }),
        detail: rincian.clone(),
        riwayat: rincian.clone(),
        versi: rincian.clone(),
        asal: rincian,
        banyak,
        cek,
    }
}
