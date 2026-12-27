//! Example values of the fields, so that a mock server and the reader see answers that look like real ones.

use serde_json::{Value, json};

const UUID: &str = "0190a5b2-7c1e-7000-8000-000000000002";
const WAKTU: &str = "2026-12-24T08:15:00+07:00";

/// Example of a text or number field by its name; `skema` decides where one name has two meanings.
fn nilai(skema: &str, nama: &str) -> Option<Value> {
    Some(match (skema, nama) {
        ("PersetujuanDto", "versi") => json!("1.0"),
        ("KomoditasDto", "id") | (_, "komoditas_id") => json!("BRS-MED"),
        ("PasarDto" | "RujukanDto", "id") | (_, "pasar_id") => json!("PSR-1171-01"),
        ("ProfilDto" | "PerangkatPushDto" | "SesiPerangkatDto", "id") => json!(UUID),
        ("KomoditasDto" | "RincianDto", "nama") => json!("Beras Medium"),
        ("PasarDto" | "RujukanDto", "nama") => json!("Pasar Peunayong"),
        ("KabupatenDto", "nama") => json!("Kota Banda Aceh"),
        ("KodeEtikDto", "judul") => json!("Kode Etik Petugas Lapangan"),
        ("PoinDto", "judul") => json!("Catat harga yang sebenarnya"),
        ("KejadianDto", "jenis") => json!("MASUK"),
        ("ResetSandiReq", "token") => json!("token-dari-tautan-email"),
        (_, "access_token" | "id_token" | "mfa_token") => json!("eyJhbGciOi..."),
        (_, "refresh_token" | "state" | "nonce") => json!("9f2c4e..."),
        (_, "token") => json!("token-fcm-dari-perangkat"),
        (_, "akurasi_m") => json!(12.5),
        (_, "alasan") => json!("Salah ketik, harga di lapak 14.500"),
        (_, "alasan_penolakan") => json!("Foto tidak menunjukkan harga"),
        (_, "backup_code") => json!("7K2M-9QXT"),
        (_, "backup_codes") => json!(["7K2M-9QXT"]),
        (_, "belum" | "local_ids") => json!([UUID]),
        (_, "browser_app") => json!("Garda Lapangan"),
        (_, "catatan") => json!("Harga sudah dicek ulang di tiga lapak"),
        (_, "code") => json!("123456"),
        (_, "device" | "perangkat") => json!("Redmi Note 12"),
        (_, "device_id" | "local_id" | "idempotency_key" | "request_id") => json!(UUID),
        (_, "dicabut") => json!(2),
        (_, "diperbarui" | "tugas_ids") => json!(["1024"]),
        (_, "id" | "harga_id" | "tugas_id") => json!("1024"),
        (_, "email") => json!("petugas@example.com"),
        (_, "entri_terkirim") => json!(120),
        (_, "foto") => json!("(isi berkas JPEG)"),
        (_, "foto_url") => json!("/v1/lapangan/harga/1024/foto"),
        (_, "foto_thumb_url") => json!("/v1/lapangan/harga/1024/foto?ukuran=thumb"),
        (_, "harga" | "median" | "median_7_hari") => json!(14_500),
        (_, "isi") => json!("Tanyakan harga ke pedagang, jangan menebak."),
        (_, "izin") => json!(["harga.input"]),
        (_, "jarak_m") => json!(35),
        (_, "judul") => json!("Harga pagi Pasar Peunayong"),
        (_, "jumlah_selesai") => json!(4),
        (_, "klien") => json!("MOBILE"),
        (_, "kode") => json!("TGS-2026-1024"),
        (_, "kode_cadangan_tersisa") => json!(8),
        (_, "kode_etik_versi_disetujui") => json!("1.0"),
        (_, "kode_undangan") => json!("kode-dari-email-undangan"),
        (_, "kota") => json!("Banda Aceh"),
        (_, "label") => json!("Petugas Lapangan"),
        (_, "lat") => json!(5.5577),
        (_, "lng") => json!(95.3222),
        (_, "lembaga") => json!("Universitas Syiah Kuala"),
        (_, "message") => json!("Harga harus lebih dari 0"),
        (_, "metode") => json!("PASSWORD"),
        (_, "mime") => json!("image/jpeg"),
        (_, "next_cursor") => json!("kursor-halaman-berikutnya"),
        (_, "pesan") => json!("Ada perbaikan penting. Perbarui aplikasi."),
        (_, "store_url") => json!("https://play.google.com/store/apps/details?id=contoh"),
        (_, "nama") => json!("Nama Petugas"),
        (_, "otpauth_url") => {
            json!("otpauth://totp/Garda%20Inflasi:petugas@example.com?secret=JBSWY3DPEHPK3PXP")
        }
        (_, "password" | "password_baru" | "password_lama") => json!("contoh-Sandi-9"),
        (_, "qr_svg") => json!("<svg>...</svg>"),
        (_, "radius_m") => json!(500),
        (_, "sampel") => json!(7),
        (_, "satuan") => json!("kg"),
        (_, "secret") => json!("JBSWY3DPEHPK3PXP"),
        (_, "selisih_persen") => json!(18.2),
        (_, "status" | "status_harga") => json!("DIAJUKAN"),
        (_, "sumber_lokasi") => json!("gps"),
        (_, "target") => json!(10),
        (_, "telepon") => json!("081234567890"),
        (_, "ukuran_byte") => json!(182_400),
        (_, "versi") => json!(2),
        (_, "versi_app") => json!("1.4.0"),
        _ => return None,
    })
}

/// Name of the shape inside a wrapper: answers repeat the fields of their data instead of pointing to them.
fn isi_dari(skema: &str) -> &str {
    ["Data_Vec_", "Data_", "Halaman_"]
        .iter()
        .find_map(|awal| skema.strip_prefix(awal))
        .unwrap_or(skema)
}

fn is_tipe(isi: &Value, tipe: &str) -> bool {
    isi["type"] == tipe
        || isi["type"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x == tipe))
}

/// Text, numbers and lists of them; the type of anything else says enough or is a shape of its own.
fn is_butuh_contoh(isi: &Value) -> bool {
    let nilai = |v: &Value| ["string", "integer", "number"].iter().any(|t| is_tipe(v, t));
    isi["enum"].is_null() && (nilai(isi) || is_tipe(isi, "array") && nilai(&isi["items"]))
}

/// Calls `f` for every field below `isi`, with the name of the shape it belongs to.
fn telusuri(skema: &str, isi: &mut Value, f: &mut impl FnMut(&str, &str, &mut Value)) {
    if let Some(field) = isi.get_mut("properties").and_then(Value::as_object_mut) {
        for (nama, isi) in field {
            f(skema, nama, isi);
            telusuri(skema, isi, f);
        }
    }
    for kunci in ["items", "allOf", "oneOf"] {
        match isi.get_mut(kunci) {
            Some(Value::Array(bagian)) => bagian.iter_mut().for_each(|b| telusuri(skema, b, f)),
            Some(bagian) => telusuri(skema, bagian, f),
            None => {}
        }
    }
}

pub(super) fn isi(doc: &mut Value) {
    let Some(semua) = doc["components"]["schemas"].as_object_mut() else {
        return;
    };
    for (skema, isi) in semua {
        telusuri(isi_dari(skema), isi, &mut |skema, nama, isi| {
            if isi.get("example").is_some() || !is_butuh_contoh(isi) {
                return;
            }
            let contoh = if isi["format"] == "date-time" {
                Some(json!(WAKTU))
            } else {
                nilai(skema, nama)
            };
            if let Some(contoh) = contoh {
                isi["example"] = contoh;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dokumen() -> Value {
        let rute = crate::rute_mobile(std::sync::Arc::default(), crate::UseCases::default());
        super::super::dokumen(&rute).unwrap()
    }

    #[test]
    fn every_field_has_an_example_of_its_own_type() {
        let mut doc = dokumen();
        let mut salah = Vec::new();
        for (skema, isi) in doc["components"]["schemas"].as_object_mut().unwrap() {
            telusuri(skema, isi, &mut |skema, nama, isi| {
                if !is_butuh_contoh(isi) {
                    return;
                }
                let cocok = match &isi["example"] {
                    Value::String(_) => is_tipe(isi, "string"),
                    Value::Array(_) => is_tipe(isi, "array"),
                    Value::Number(n) => is_tipe(isi, "number") || n.is_i64() && is_tipe(isi, "integer"),
                    _ => false,
                };
                if !cocok {
                    salah.push(format!("{skema}.{nama}: {}", isi["type"]));
                }
            });
        }
        assert!(salah.is_empty(), "{salah:#?}");
    }

    /// A generator of client code stops at a name that is not in the document.
    #[test]
    fn every_reference_exists() {
        let doc = dokumen();
        let teks = doc.to_string();
        for rujukan in teks.split("\"#/components/schemas/").skip(1) {
            let nama = rujukan.split('"').next().unwrap();
            assert!(!doc["components"]["schemas"][nama].is_null(), "{nama}");
        }
    }
}
