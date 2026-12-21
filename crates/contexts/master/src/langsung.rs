//! Direct edits of master data by the system administrator: which columns each entity has and their values.

use kernel::KernelError;
use serde_json::{Map, Value};

use crate::usulan::{Bidang, Nilai, baca, bidang};

/// Bounding box of Indonesia, so a swapped or mistyped coordinate is refused.
const LAT: Nilai = Nilai::Desimal(-11.0, 6.5);
const LNG: Nilai = Nilai::Desimal(94.0, 141.0);

const KOMODITAS: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    bidang("kategori", "text", Nilai::Teks(100), true),
    bidang("satuan", "text", Nilai::Teks(50), true),
    bidang("harga_acuan", "int", Nilai::Bulat(1, i32::MAX as i64), true),
    bidang("shelf_life_hari", "int", Nilai::Bulat(1, 3650), true),
    bidang("pilot", "bool", Nilai::Bool, false),
    bidang(
        "status",
        "status_master",
        Nilai::Pilihan(&["AKTIF", "MENUNGGU_PERSETUJUAN", "DIARSIPKAN"]),
        false,
    ),
];

const PASAR: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    bidang("kabupaten_kode", "text", Nilai::Digit(4), true),
    bidang("kecamatan_kode", "text", Nilai::DigitOpsional(7), false),
    bidang("lat", "float8", LAT, true),
    bidang("lng", "float8", LNG, true),
    bidang("radius_meter", "int", Nilai::Bulat(1, 10_000), false),
    bidang("aktif", "bool", Nilai::Bool, false),
];

const KECAMATAN: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    bidang("kabupaten_kode", "text", Nilai::Digit(4), true),
    bidang("kode_dagri", "text", Nilai::TeksOpsional(10), false),
];

const SATUAN: &[Bidang] = &[bidang("nama", "text", Nilai::Teks(100), true)];

const PEDAGANG: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    bidang("pasar_id", "text", Nilai::Teks(255), true),
    bidang("aktif", "bool", Nilai::Bool, false),
];

const LOKASI: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(160), true),
    bidang("kabupaten_kode", "text", Nilai::Digit(4), true),
    bidang("kecamatan_kode", "text", Nilai::DigitOpsional(7), false),
    bidang("komoditas_utama", "text", Nilai::TeksBolehKosong(120), false),
    bidang("luas_ha", "numeric", Nilai::DesimalOpsional(0.0, 1e7), false),
    bidang("estimasi_panen_ton", "numeric", Nilai::DesimalOpsional(0.0, 1e7), false),
    bidang("populasi", "int", Nilai::BulatOpsional(0, i32::MAX as i64), false),
    bidang("lat", "float8", LAT, true),
    bidang("lng", "float8", LNG, true),
    bidang("aktif", "bool", Nilai::Bool, false),
];

#[derive(Debug, Clone, Copy)]
pub struct EntitasLangsung {
    pub nama: &'static str,
    pub tabel: &'static str,
    pub bidang: &'static [Bidang],
    /// The table has a `versi` column for optimistic locking.
    pub berversi: bool,
    /// Value of `lokasi_spasial.jenis`, for the two entities that share that table.
    pub jenis: Option<&'static str>,
    kode: fn(&str) -> bool,
}

const fn entitas(
    nama: &'static str,
    tabel: &'static str,
    bidang: &'static [Bidang],
    berversi: bool,
    jenis: Option<&'static str>,
    kode: fn(&str) -> bool,
) -> EntitasLangsung {
    EntitasLangsung { nama, tabel, bidang, berversi, jenis, kode }
}

fn kode_umum(k: &str) -> bool {
    k.len() <= 32 && k.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.' | b'/'))
}

fn kode_kecamatan(k: &str) -> bool {
    k.len() == 7 && k.bytes().all(|c| c.is_ascii_digit())
}

pub const ENTITAS: &[EntitasLangsung] = &[
    entitas("komoditas", "komoditas", KOMODITAS, true, None, kode_umum),
    entitas("pasar", "pasar", PASAR, true, None, kode_umum),
    entitas("kecamatan", "kecamatan", KECAMATAN, false, None, kode_kecamatan),
    entitas("satuan", "satuan", SATUAN, false, None, kode_umum),
    entitas("pedagang", "pedagang", PEDAGANG, false, None, kode_umum),
    entitas("pertanian", "lokasi_spasial", LOKASI, true, Some("PERTANIAN"), kode_umum),
    entitas("perkampungan", "lokasi_spasial", LOKASI, true, Some("PERKAMPUNGAN"), kode_umum),
];

impl EntitasLangsung {
    pub fn cari(nama: &str) -> Result<&'static Self, KernelError> {
        ENTITAS.iter().find(|e| e.nama == nama).ok_or_else(|| {
            let daftar: Vec<_> = ENTITAS.iter().map(|e| e.nama).collect();
            KernelError::Validation(format!("entitas master harus salah satu dari: {}", daftar.join(", ")))
        })
    }

    pub fn periksa_kode(&self, kode: &str) -> Result<String, KernelError> {
        let kode = kode.trim();
        if kode.is_empty() || !(self.kode)(kode) {
            return Err(KernelError::Validation(format!("kode {} tidak valid", self.nama)));
        }
        Ok(kode.to_string())
    }

    /// Checked column values of a request; `baru` requires every mandatory column. `kode` is not a column here.
    pub fn validasi(&self, isi: &Value, baru: bool) -> Result<Map<String, Value>, KernelError> {
        let salah = |pesan: String| KernelError::Validation(pesan);
        let isi = isi.as_object().ok_or_else(|| salah("isi harus berupa objek JSON".into()))?;
        let mut out = Map::new();
        for (nama, nilai) in isi.iter().filter(|(n, _)| *n != "kode") {
            let b = self
                .bidang
                .iter()
                .find(|b| b.nama == nama)
                .ok_or_else(|| salah(format!("bidang {nama} tidak dikenal untuk {}", self.nama)))?;
            out.insert(nama.clone(), baca(b, nilai).map_err(|e| salah(format!("{nama} {e}")))?);
        }
        if baru
            && let Some(b) = self.bidang.iter().find(|b| b.wajib_tambah && !out.contains_key(b.nama))
        {
            return Err(salah(format!("bidang {} wajib diisi", b.nama)));
        }
        if out.is_empty() {
            return Err(salah("tidak ada bidang yang diubah".into()));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn payloads_of_the_web_dialog_are_accepted() {
        for (nama, isi) in [
            ("satuan", json!({ "kode": "karung", "nama": "Karung" })),
            ("pedagang", json!({ "kode": "P-01", "nama": "Uji", "pasar_id": "PSR-1", "aktif": true })),
            ("kecamatan", json!({ "kode": "1171999", "nama": "Uji", "kabupaten_kode": "1171", "kode_dagri": null })),
            (
                "pertanian",
                json!({ "kode": "TANI-9", "nama": "Uji", "kabupaten_kode": "1171", "komoditas_utama": "", "luas_ha": 2.5,
                        "estimasi_panen_ton": null, "populasi": null, "lat": 5.5, "lng": 95.3, "aktif": true }),
            ),
        ] {
            let e = EntitasLangsung::cari(nama).unwrap();
            assert!(e.periksa_kode(isi["kode"].as_str().unwrap()).is_ok(), "{nama}");
            assert!(!e.validasi(&isi, true).unwrap().contains_key("kode"), "{nama}");
        }
    }

    #[test]
    fn missing_or_wrong_values_are_refused_instead_of_replaced() {
        let pasar = EntitasLangsung::cari("pasar").unwrap();
        assert!(pasar.validasi(&json!({ "nama": "x", "kabupaten_kode": "1171" }), true).is_err(), "no location");
        assert!(pasar.validasi(&json!({ "lat": 95.3, "lng": 5.5 }), false).is_err(), "swapped coordinates");
        assert!(pasar.validasi(&json!({ "aktif": false }), false).is_ok());
        assert!(pasar.validasi(&json!({ "versi": 7 }), false).is_err());
        assert!(EntitasLangsung::cari("pengguna").is_err());
        assert!(EntitasLangsung::cari("kecamatan").unwrap().periksa_kode("117").is_err());
    }
}
