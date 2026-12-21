//! Rules of a master-data change proposal: which fields may change, their values, and the errors the web knows.

use kernel::KernelError;
use serde_json::{Map, Value};

/// Errors with a code the web turns into advice (`KODE_*` in `master-perubahan.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Penolakan {
    UsulanTidakAda,
    EntitasTidakAda,
    TanpaPerubahan,
    UsulanMenunggu,
    KodeSudahAda,
    StatusTidakSesuai,
    BukanMenunggu,
    PemisahanTugas,
    BukanPengaju,
    Kedaluwarsa,
    Dirujuk,
    AdaUsulan,
}

impl Penolakan {
    /// `(http status, code, message)`.
    pub fn rincian(self) -> (u16, &'static str, &'static str) {
        match self {
            Self::UsulanTidakAda => (404, "NOT_FOUND", "usulan tidak ditemukan"),
            Self::EntitasTidakAda => (404, "NOT_FOUND", "data master tidak ditemukan"),
            Self::TanpaPerubahan => (400, "TANPA_PERUBAHAN", "usulan tidak mengubah apa pun"),
            Self::UsulanMenunggu => {
                (409, "USULAN_MENUNGGU", "data ini sudah punya usulan yang menunggu persetujuan")
            }
            Self::KodeSudahAda => (409, "KODE_SUDAH_ADA", "kode sudah dipakai"),
            Self::StatusTidakSesuai => {
                (409, "STATUS_TIDAK_SESUAI", "status data tidak mengizinkan perubahan")
            }
            Self::BukanMenunggu => (409, "BUKAN_MENUNGGU", "usulan sudah diputuskan"),
            Self::PemisahanTugas => {
                (403, "PEMISAHAN_TUGAS", "pengaju tidak boleh memutuskan usulannya sendiri")
            }
            Self::BukanPengaju => {
                (403, "BUKAN_PENGAJU", "hanya pengaju yang boleh membatalkan usulan")
            }
            Self::Kedaluwarsa => {
                (409, "USULAN_KEDALUWARSA", "data sudah berubah sejak usulan diajukan")
            }
            Self::Dirujuk => (
                409,
                "MASTER_DIRUJUK",
                "data masih dirujuk data lain; arsipkan atau nonaktifkan sebagai gantinya",
            ),
            Self::AdaUsulan => {
                (409, "MASTER_ADA_USULAN", "masih ada usulan yang menunggu untuk data ini")
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum GalatMaster {
    Ditolak(Penolakan),
    Lain(KernelError),
}

impl From<KernelError> for GalatMaster {
    fn from(e: KernelError) -> Self {
        Self::Lain(e)
    }
}

impl From<Penolakan> for GalatMaster {
    fn from(p: Penolakan) -> Self {
        Self::Ditolak(p)
    }
}

/// Decision on a pending proposal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keputusan {
    Setujui,
    Tolak,
    Batalkan,
}

impl Keputusan {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Setujui => "SETUJUI",
            Self::Tolak => "TOLAK",
            Self::Batalkan => "BATALKAN",
        }
    }

    /// Whether `aktor` may take this decision: a proposer never decides on their own proposal, and only the
    /// proposer withdraws it.
    pub fn periksa(self, aktor_pengaju: bool) -> Result<(), Penolakan> {
        match self {
            Self::Setujui | Self::Tolak if aktor_pengaju => Err(Penolakan::PemisahanTugas),
            Self::Batalkan if !aktor_pengaju => Err(Penolakan::BukanPengaju),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Nilai {
    /// Text of at most this many characters.
    Teks(usize),
    TeksBolehKosong(usize),
    /// Text, or `null` (also written for an empty text).
    TeksOpsional(usize),
    Bulat(i64, i64),
    BulatOpsional(i64, i64),
    Desimal(f64, f64),
    DesimalOpsional(f64, f64),
    Pilihan(&'static [&'static str]),
    Bool,
    /// Exactly this many digits.
    Digit(usize),
    /// Digits, or `null` to clear the field.
    DigitOpsional(usize),
}

#[derive(Debug, Clone, Copy)]
pub struct Bidang {
    pub nama: &'static str,
    /// PostgreSQL type used when the value is read back from JSON.
    pub tipe_sql: &'static str,
    pub(crate) nilai: Nilai,
    pub(crate) wajib_tambah: bool,
    hanya_tambah: bool,
}

pub(crate) const fn bidang(
    nama: &'static str,
    tipe_sql: &'static str,
    nilai: Nilai,
    wajib_tambah: bool,
) -> Bidang {
    Bidang { nama, tipe_sql, nilai, wajib_tambah, hanya_tambah: false }
}

const KOMODITAS: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    bidang("kategori", "text", Nilai::Teks(100), true),
    bidang("satuan", "text", Nilai::Teks(50), true),
    bidang("harga_acuan", "int", Nilai::Bulat(1, i32::MAX as i64), true),
    bidang("shelf_life_hari", "int", Nilai::Bulat(1, 3650), true),
    bidang("pilot", "bool", Nilai::Bool, true),
];

const PASAR: &[Bidang] = &[
    bidang("nama", "text", Nilai::Teks(255), true),
    Bidang {
        nama: "kabupaten_kode",
        tipe_sql: "text",
        nilai: Nilai::Digit(4),
        wajib_tambah: true,
        hanya_tambah: true,
    },
    bidang("lat", "float8", Nilai::Desimal(-90.0, 90.0), true),
    bidang("lng", "float8", Nilai::Desimal(-180.0, 180.0), true),
    bidang("radius_meter", "int", Nilai::Bulat(1, 10_000), false),
    bidang("aktif", "bool", Nilai::Bool, false),
    bidang("kecamatan_kode", "text", Nilai::DigitOpsional(7), false),
];

/// Master table with an approval queue. Names are fixed here, never taken from a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entitas {
    Komoditas,
    Pasar,
}

impl Entitas {
    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw {
            "komoditas" => Ok(Self::Komoditas),
            "pasar" => Ok(Self::Pasar),
            _ => Err(KernelError::Validation("entitas harus komoditas atau pasar".into())),
        }
    }

    pub fn tabel(self) -> &'static str {
        match self {
            Self::Komoditas => "komoditas",
            Self::Pasar => "pasar",
        }
    }

    /// Fields that may be proposed, in display order.
    pub fn bidang(self) -> &'static [Bidang] {
        match self {
            Self::Komoditas => KOMODITAS,
            Self::Pasar => PASAR,
        }
    }

    fn maks_kode(self) -> usize {
        match self {
            Self::Komoditas => 30,
            Self::Pasar => 50,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jenis {
    Tambah,
    Ubah,
}

impl Jenis {
    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw {
            "TAMBAH" => Ok(Self::Tambah),
            "UBAH" => Ok(Self::Ubah),
            _ => Err(KernelError::Validation("jenis harus TAMBAH atau UBAH".into())),
        }
    }

    pub fn nama(self) -> &'static str {
        match self {
            Self::Tambah => "TAMBAH",
            Self::Ubah => "UBAH",
        }
    }
}

/// Normalized value of a field, or why it is not acceptable.
pub(crate) fn baca(b: &Bidang, v: &Value) -> Result<Value, String> {
    let kosong = v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty());
    let nilai = match b.nilai {
        Nilai::TeksOpsional(_) | Nilai::DigitOpsional(_) if kosong => return Ok(Value::Null),
        Nilai::BulatOpsional(..) | Nilai::DesimalOpsional(..) if v.is_null() => return Ok(Value::Null),
        Nilai::TeksBolehKosong(_) if kosong => return Ok("".into()),
        lain => lain,
    };
    match nilai {
        Nilai::Teks(maks) | Nilai::TeksOpsional(maks) | Nilai::TeksBolehKosong(maks) => {
            let s = v.as_str().map(str::trim).ok_or("harus berupa teks")?;
            kernel::reject_unsafe_chars(b.nama, s, false).map_err(|_| "memuat karakter yang tidak diizinkan")?;
            if s.is_empty() || s.chars().count() > maks {
                return Err(format!("harus 1–{maks} karakter"));
            }
            Ok(s.into())
        }
        Nilai::Bulat(min, maks) | Nilai::BulatOpsional(min, maks) => v
            .as_i64()
            .filter(|n| (min..=maks).contains(n))
            .map(Value::from)
            .ok_or_else(|| format!("harus bilangan bulat {min}–{maks}")),
        Nilai::Desimal(min, maks) | Nilai::DesimalOpsional(min, maks) => v
            .as_f64()
            .filter(|n| (min..=maks).contains(n))
            .map(Value::from)
            .ok_or_else(|| format!("harus angka {min}–{maks}")),
        Nilai::Bool => v.as_bool().map(Value::from).ok_or_else(|| "harus true atau false".into()),
        Nilai::Pilihan(daftar) => v
            .as_str()
            .filter(|s| daftar.contains(s))
            .map(Value::from)
            .ok_or_else(|| format!("harus salah satu dari {}", daftar.join(", "))),
        Nilai::Digit(n) | Nilai::DigitOpsional(n) => v
            .as_str()
            .map(str::trim)
            .filter(|s| s.len() == n && s.bytes().all(|c| c.is_ascii_digit()))
            .map(Value::from)
            .ok_or_else(|| format!("harus {n} digit")),
    }
}

/// Check a proposal and return its fields with normalized values.
///
/// References to other tables (unit, regency, district) are checked by the repository.
pub fn validasi(
    entitas: Entitas,
    jenis: Jenis,
    kode: &str,
    isi: &Map<String, Value>,
) -> Result<Map<String, Value>, GalatMaster> {
    let salah = |pesan: String| GalatMaster::Lain(KernelError::Validation(pesan));
    if jenis == Jenis::Tambah {
        let maks = entitas.maks_kode();
        let pola = |c: u8| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-';
        if !(2..=maks).contains(&kode.len()) || !kode.bytes().all(pola) || kode.starts_with('-') {
            return Err(salah(format!(
                "kode baru harus huruf kapital, angka, atau tanda hubung (2–{maks} karakter)"
            )));
        }
    }
    let mut out = Map::new();
    for (nama, nilai) in isi {
        let b = entitas
            .bidang()
            .iter()
            .find(|b| b.nama == nama)
            .ok_or_else(|| salah(format!("bidang {nama} tidak dapat diubah")))?;
        if b.hanya_tambah && jenis == Jenis::Ubah {
            return Err(salah(format!("bidang {nama} hanya diisi saat menambah data baru")));
        }
        out.insert(nama.clone(), baca(b, nilai).map_err(|e| salah(format!("{nama} {e}")))?);
    }
    if jenis == Jenis::Tambah {
        if let Some(b) = entitas.bidang().iter().find(|b| b.wajib_tambah && !out.contains_key(b.nama)) {
            return Err(salah(format!("bidang {} wajib diisi untuk data baru", b.nama)));
        }
        if entitas == Entitas::Pasar {
            out.entry("radius_meter").or_insert_with(|| 400.into());
            out.entry("aktif").or_insert_with(|| true.into());
        }
    }
    if out.is_empty() {
        return Err(Penolakan::TanpaPerubahan.into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn periksa(e: Entitas, j: Jenis, kode: &str, isi: Value) -> Result<Map<String, Value>, String> {
        validasi(e, j, kode, isi.as_object().expect("object")).map_err(|e| match e {
            GalatMaster::Ditolak(p) => p.rincian().1.to_string(),
            GalatMaster::Lain(k) => k.to_string(),
        })
    }

    #[test]
    fn only_known_fields_with_sane_values_pass() {
        let ok = periksa(Entitas::Komoditas, Jenis::Ubah, "BWM", json!({ "nama": " Bawang ", "harga_acuan": 40000 }));
        assert_eq!(ok.unwrap(), *json!({ "nama": "Bawang", "harga_acuan": 40000 }).as_object().unwrap());
        for buruk in [
            json!({ "status": "AKTIF" }),
            json!({ "versi": 9 }),
            json!({ "harga_acuan": 0 }),
            json!({ "harga_acuan": 1.5 }),
            json!({ "nama": "" }),
        ] {
            assert!(periksa(Entitas::Komoditas, Jenis::Ubah, "BWM", buruk).is_err());
        }
        assert_eq!(periksa(Entitas::Komoditas, Jenis::Ubah, "BWM", json!({})).unwrap_err(), "TANPA_PERUBAHAN");
    }

    #[test]
    fn a_new_market_needs_its_location_and_gets_defaults() {
        let isi = json!({ "nama": "Pasar Uji", "kabupaten_kode": "1171", "lat": 5.5, "lng": 95.3 });
        let ok = periksa(Entitas::Pasar, Jenis::Tambah, "PSR-UJI", isi.clone()).unwrap();
        assert_eq!((&ok["radius_meter"], &ok["aktif"]), (&json!(400), &json!(true)));
        assert!(periksa(Entitas::Pasar, Jenis::Tambah, "psr", isi.clone()).is_err());
        assert!(periksa(Entitas::Pasar, Jenis::Ubah, "PSR-UJI", isi).is_err(), "regency is fixed after creation");
        assert!(periksa(Entitas::Pasar, Jenis::Tambah, "PSR-UJI", json!({ "nama": "x" })).is_err());
        let kosong = periksa(Entitas::Pasar, Jenis::Ubah, "PSR-UJI", json!({ "kecamatan_kode": null })).unwrap();
        assert!(kosong["kecamatan_kode"].is_null());
    }

    #[test]
    fn proposer_and_approver_are_different_people() {
        assert_eq!(Keputusan::Setujui.periksa(true), Err(Penolakan::PemisahanTugas));
        assert_eq!(Keputusan::Tolak.periksa(true), Err(Penolakan::PemisahanTugas));
        assert_eq!(Keputusan::Batalkan.periksa(false), Err(Penolakan::BukanPengaju));
        assert_eq!(Keputusan::Batalkan.periksa(true), Ok(()));
        assert_eq!(Keputusan::Setujui.periksa(false), Ok(()));
    }
}
