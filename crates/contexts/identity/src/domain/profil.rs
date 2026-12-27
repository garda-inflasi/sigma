use chrono::{DateTime, Utc};
use kernel::{KernelError, ValidationError, validate_name};

use super::akun::Akun;

const MIN_NAMA: usize = 3;
const MAKS_NAMA: usize = 100;

/// The account as its owner sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profil {
    pub akun: Akun,
    pub peran_label: Option<String>,
    pub lapis: String,
    pub status: String,
    pub telepon: Option<String>,
    pub kabupaten_nama: Option<String>,
    pub terakhir_masuk: Option<DateTime<Utc>>,
    pub dibuat: DateTime<Utc>,
    /// Only while the second step is on.
    pub kode_cadangan_tersisa: Option<i64>,
    pub kode_etik_versi: Option<String>,
}

pub fn nama_valid(raw: &str) -> Result<String, ValidationError> {
    let salah = |teks: String| ValidationError::new("nama", teks);
    match raw.trim().chars().count() {
        n if n < MIN_NAMA => Err(salah(format!("Nama minimal {MIN_NAMA} karakter"))),
        n if n > MAKS_NAMA => Err(salah(format!("Nama maksimal {MAKS_NAMA} karakter"))),
        _ => validate_name("nama", raw, MAKS_NAMA).map_err(|e| match e {
            KernelError::Validation(teks) => salah(teks),
            e => salah(e.to_string()),
        }),
    }
}

/// Indonesian number in E.164 form; `None` for an empty text, which removes the number.
/// Same rule as `chk_pengguna_telepon` and the web form: 8 to 13 digits after 62, not starting with 0.
pub fn telepon_valid(raw: &str) -> Result<Option<String>, ValidationError> {
    let teks: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && !"-.()".contains(*c))
        .collect();
    if teks.is_empty() {
        return Ok(None);
    }
    ["+62", "62", "0"]
        .iter()
        .find_map(|awalan| teks.strip_prefix(awalan))
        .filter(|n| {
            (8..=13).contains(&n.len()) && !n.starts_with('0') && n.bytes().all(|b| b.is_ascii_digit())
        })
        .map(|n| Some(format!("+62{n}")))
        .ok_or_else(|| ValidationError::new("telepon", "Nomor telepon tidak valid"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_are_stored_in_one_form() {
        let baku = |t: &str| telepon_valid(t).unwrap();
        for t in ["0812-3456-7890", "+62 812 3456 7890", "6281234567890"] {
            assert_eq!(baku(t).as_deref(), Some("+6281234567890"), "{t}");
        }
        assert_eq!(baku(" "), None);
        for t in [
            "12345",
            "+62012345678",
            "+6281234",
            "+6281234567890123",
            "0812abc4567",
        ] {
            assert!(telepon_valid(t).is_err(), "{t}");
        }
    }

    #[test]
    fn names_have_a_sane_length() {
        assert_eq!(nama_valid("  Uji Nama ").unwrap(), "Uji Nama");
        for n in ["ab", "a\u{0}bc", &"x".repeat(101)] {
            assert!(nama_valid(n).is_err(), "{n}");
        }
    }
}
