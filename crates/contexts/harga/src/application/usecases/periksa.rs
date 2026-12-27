//! The automatic checks, for a new price and for one that is changed.

use chrono::{DateTime, TimeDelta, Utc};
use kernel::RepoError;

use crate::application::ports::outbound::{AcuanKiriman, DataPeriksa, HargaTx};
use crate::domain::bentrok::{HARI_MEDIAN, Pembanding, RincianKonflik, pilih_median};
use crate::domain::kiriman::{IsiKiriman, SumberLokasi};
use crate::domain::validasi::{HasilValidasi, KonteksValidasi, acuan_tipe, validasi};

pub(super) fn periksa(
    isi: &IsiKiriman,
    foto_menyusul: bool,
    acuan: &AcuanKiriman,
    data: DataPeriksa,
) -> HasilValidasi {
    let konteks = KonteksValidasi {
        batas: data.batas,
        pasar_lat: acuan.lat,
        pasar_lng: acuan.lng,
        radius_meter: acuan.radius_meter,
        harga_acuan: acuan_tipe(acuan.harga_acuan, isi.tipe.nama()),
        histori: data.histori,
        duplikat: data.duplikat,
    };
    let mut cek = validasi(isi.harga.nilai(), isi.lokasi.map(|l| (l.lat, l.lng)), &konteks);
    cek.flag.lokasi_simulasi = isi
        .lokasi
        .is_some_and(|l| l.sumber == Some(SumberLokasi::Simulasi));
    cek.flag.foto_menyusul = foto_menyusul;
    cek
}

pub(super) async fn rincian_konflik(
    tx: &mut dyn HargaTx,
    isi: &IsiKiriman,
    kabupaten_kode: &str,
    pembanding: &Pembanding,
    sekarang: DateTime<Utc>,
) -> Result<RincianKonflik, RepoError> {
    let sejak = sekarang - TimeDelta::days(HARI_MEDIAN);
    let (pasar, kabupaten) = tx.median(isi, kabupaten_kode, sejak).await?;
    let median = pilih_median(pasar, kabupaten);
    Ok(RincianKonflik::baru(isi.harga, pembanding, median))
}
