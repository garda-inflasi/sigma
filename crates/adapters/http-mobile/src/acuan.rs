//! Reference data for working without a connection.

mod dto;

use axum::Extension;
use axum::response::Response;
use axum::routing::get;
use http::{HeaderMap, Method};
use http_core::ApiError;
use lapangan::application::LapanganUseCases;

pub use dto::{AcuanDto, IsiAcuanDto};

use crate::balasan::{Data, IdPermintaan, jawab_bersyarat, versi_isi};
use crate::rute::{Daftar, Siap, berizin};
use crate::tugas::errors::galat;

pub(crate) fn rute(uc: Option<LapanganUseCases>) -> Daftar {
    Daftar::default().rute(
        Method::GET,
        berizin("/v1/lapangan/acuan", "harga.input"),
        get(acuan).layer(Extension(Siap::baru(uc))),
    )
}

/// Data acuan
///
/// Pasar dan komoditas aktif di seluruh provinsi serta median harga tervalidasi 7 hari terakhir, untuk dipakai saat
/// luring. Isinya bisa tertinggal paling lama satu menit. `versi` hanya berubah bila pasar,
/// komoditas, atau median berubah.
///
/// **Median.** `cakupan` bernilai `PASAR` bila pasar itu punya minimal 3 harga, selain itu `KABUPATEN`. Bila kabupatennya
/// juga kurang, barisnya tidak ada: jangan tampilkan pembanding. Batas warna peringatan ditentukan aplikasi.
///
/// **Jarak ke pasar.** Rumus haversine dengan jari-jari bumi R = 6.371.000 m, sudut dalam radian:
///
/// `h = sin²(Δlat/2) + cos(lat1) · cos(lat2) · sin²(Δlng/2)`, `jarak = 2 · R · asin(√h)`
///
/// Titik berada di area pasar bila `jarak <= radius_m`, dibandingkan **sebelum** dibulatkan. Ini hanya pratinjau;
/// `dalam_geofence` dari `POST /v1/lapangan/harga` yang menentukan. Titik uji:
///
/// | lat1, lng1 | lat2, lng2 | jarak (m, dibulatkan) | radius 400 m |
/// | --- | --- | --- | --- |
/// | 5.55, 95.32 | 5.55, 95.32 | 0 | di dalam |
/// | 5.55, 95.32 | 5.553597, 95.32 | 400 | di dalam |
/// | 5.55, 95.32 | 5.553598, 95.32 | 400 | di luar |
/// | 5.55, 95.32 | 5.55, 95.3236 | 398 | di dalam |
/// | 5.5631, 95.3218 | 5.5577, 95.3172 | 787 | di luar |
/// | 5.55, 95.32 | 5.8942, 95.3192 | 38273 | di luar |
#[utoipa::path(get, path = "/v1/lapangan/acuan", tag = "Acuan",
    params(("If-None-Match" = Option<String>, Header, description = "`ETag` dari balasan sebelumnya")),
    responses(
        (status = 200, body = Data<AcuanDto>, headers(("ETag" = String, description = "Kirim kembali apa adanya di `If-None-Match`; proxy bisa menambahkan akhiran"))),
        (status = 304, description = "Belum berubah; tanpa body")))]
pub async fn acuan(
    IdPermintaan(id): IdPermintaan,
    Extension(uc): Extension<Siap<LapanganUseCases>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let acuan = uc.ambil()?.acuan.jalankan().await.map_err(galat)?;
    let dibuat_pada = acuan.dibuat_pada;
    let isi = IsiAcuanDto::try_from(acuan)?;
    let versi = versi_isi(&isi)?;
    let data = AcuanDto {
        versi: versi.clone(),
        dibuat_pada,
        isi,
    };
    Ok(jawab_bersyarat(&headers, &id, &versi, data))
}

#[cfg(test)]
mod tests {
    use harga::domain::validasi::jarak_meter;
    use harga::testing::TITIK_JARAK;
    use utoipa::Path;

    #[test]
    fn the_documented_distances_are_the_ones_of_the_server() {
        let doc = super::__path_acuan::operation().description.unwrap();
        for t in TITIK_JARAK {
            let ((lat1, lng1), (lat2, lng2)) = (t.dari, t.ke);
            let jarak = jarak_meter(lat1, lng1, lat2, lng2);
            assert_eq!(
                (jarak.round() as i64, jarak <= 400.0),
                (t.jarak_m, t.dalam_400_m),
                "{t:?}"
            );
            let di = if t.dalam_400_m { "di dalam" } else { "di luar" };
            let baris = format!("| {lat1}, {lng1} | {lat2}, {lng2} | {} | {di} |", t.jarak_m);
            assert!(doc.contains(&baris), "{baris}");
        }
    }
}
