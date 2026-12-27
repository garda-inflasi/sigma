//! `openapi/mobile.json`: only the routes that belong to the contract, the ones of this crate.
//!
//! Shapes come from the handlers. Sign-in, permission, headers and errors are filled in from the route list, so the
//! document cannot promise something else than the server enforces.

use http::Method;
use http_core::{AuthMode, RoutePolicy};
use serde_json::{Value, json};
use utoipa::OpenApi;

use crate::galat::Galat;
use crate::harga::KonflikDto;
use crate::rute::Daftar;

mod contoh;

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Garda Lapangan API",
        description = "API aplikasi Garda Lapangan. Id selalu string; jangan menguraikan isinya. Waktu RFC 3339."
    ),
    paths(
        crate::versi::versi_app,
        crate::masuk::login,
        crate::masuk::validasi_mfa,
        crate::masuk::sso_status,
        crate::masuk::google_mulai,
        crate::masuk::google,
        crate::masuk::aktivasi,
        crate::masuk::lupa_sandi,
        crate::masuk::reset_sandi,
        crate::masuk::refresh,
        crate::masuk::logout,
        crate::masuk::logout_all,
        crate::perangkat::daftar,
        crate::perangkat::cabut,
        crate::perangkat::cabut_lain,
        crate::perangkat::riwayat_masuk,
        crate::perangkat::aktivitas,
        crate::profil::saya,
        crate::profil::ubah,
        crate::profil::ganti_sandi,
        crate::profil::siapkan_mfa,
        crate::profil::aktifkan_mfa,
        crate::profil::kode_cadangan,
        crate::profil::nonaktifkan_mfa,
        crate::push::daftar,
        crate::push::hapus,
        crate::harga::kirim_harga,
        crate::harga::harga_saya,
        crate::harga::ubah_harga,
        crate::harga::beri_catatan,
        crate::harga::rincian::detail_harga,
        crate::harga::rincian::riwayat_harga,
        crate::harga::rincian::versi_harga,
        crate::harga::rincian::asal_harga,
        crate::sinkron::sync_batch,
        crate::sinkron::sync_cek,
        crate::tugas::tugas_saya,
        crate::tugas::detail_tugas,
        crate::tugas::selesaikan_tugas,
        crate::acuan::acuan,
        crate::kinerja::kinerja,
        crate::kode_etik::kode_etik,
        crate::kode_etik::setujui,
        crate::foto::unggah_foto,
        crate::foto::unduh_foto,
    ),
    components(schemas(Galat, KonflikDto, crate::versi::Platform))
)]
struct Dokumen;

fn header(nama: &str, wajib: bool, keterangan: &str, contoh: &str) -> Value {
    json!({ "in": "header", "name": nama, "required": wajib, "description": keterangan,
            "schema": { "type": "string" }, "example": contoh })
}

fn galat(keterangan: &str) -> Value {
    json!({ "description": keterangan,
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Galat" } } } })
}

fn lengkapi(operasi: &mut Value, kebijakan: &RoutePolicy) {
    let bearer = kebijakan.auth_mode == AuthMode::Bearer;
    let wajib = kebijakan.path_template != crate::VERSI_PATH;
    operasi["security"] = if bearer {
        json!([{ "bearer": [] }])
    } else {
        json!([])
    };
    if let Some(izin) = &kebijakan.required_permission {
        operasi["x-izin"] = izin.split('|').collect::<Vec<_>>().into();
    }
    let umum = [
        header("X-App-Version", wajib, "Versi aplikasi", "1.4.0"),
        header("X-Platform", wajib, "`android` atau `ios`", "android"),
        header(
            "X-Device-Id",
            false,
            "UUID pemasangan",
            "0190a5b2-7c1e-7000-8000-000000000001",
        ),
    ];
    match operasi["parameters"].as_array_mut() {
        Some(ada) => ada.extend(umum),
        None => operasi["parameters"] = umum.to_vec().into(),
    }
    let mut kode = vec![
        ("400", "Bentuk permintaan salah"),
        ("429", "Terlalu banyak permintaan; lihat `Retry-After`"),
    ];
    if wajib {
        kode.push((
            "426",
            "Versi aplikasi di bawah minimum; antrean luring tidak boleh dihapus",
        ));
    }
    if bearer {
        kode.extend([
            ("401", "Token tidak ada, kedaluwarsa, atau dicabut"),
            ("403", "Tidak berizin"),
        ]);
    }
    kode.extend([
        ("500", "Kesalahan server"),
        ("503", "Layanan tidak tersedia; aman diulang"),
    ]);
    for (status, keterangan) in kode {
        if operasi["responses"][status].is_null() {
            operasi["responses"][status] = galat(keterangan);
        }
    }
}

/// Key of `metode` in a path item.
pub(crate) fn kunci(metode: &Method) -> String {
    metode.as_str().to_ascii_lowercase()
}

pub fn dokumen(rute: &Daftar) -> Result<Value, serde_json::Error> {
    let mut doc = serde_json::to_value(Dokumen::openapi())?;
    // The contract has its own life; the version of the workspace says nothing about it.
    doc["info"]["version"] = "1".into();
    if let Some(info) = doc["info"].as_object_mut() {
        info.remove("license");
    }
    doc["components"]["securitySchemes"] =
        json!({ "bearer": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT" } });
    doc["components"]["x-kode-galat"] = serde_json::to_value(crate::kode_galat::KODE)?;
    for (metode, kebijakan) in &rute.kebijakan {
        let operasi = &mut doc["paths"][&kebijakan.path_template][kunci(metode)];
        if operasi.is_object() {
            lengkapi(operasi, kebijakan);
        }
    }
    contoh::isi(&mut doc);
    Ok(doc)
}
