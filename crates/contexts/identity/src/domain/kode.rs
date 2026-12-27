//! Codes of the second sign-in step.

use uuid::Uuid;

pub const JUMLAH_KODE_CADANGAN: usize = 10;

/// `true` for six digits, the only form a TOTP code has.
pub fn is_kode_totp(kode: &str) -> bool {
    kode.len() == 6 && kode.bytes().all(|b| b.is_ascii_digit())
}

/// Text whose hash is stored for a backup code: `<user id>:<CODE without dashes and spaces>`.
pub fn teks_kode_cadangan(pengguna_id: &str, kode: &str) -> String {
    let kode: String = kode.chars().filter(|c| !matches!(c, ' ' | '-')).collect();
    format!("{pengguna_id}:{}", kode.to_ascii_uppercase())
}

/// Texts under which a backup code may be stored. Codes older than migration 110 use the pre-UUID id; codes issued
/// between the move to this API and the present form hash the lowercase code alone.
pub fn bentuk_kode_cadangan(pengguna_id: Uuid, id_lama: Option<&str>, kode: &str) -> Vec<String> {
    let mut bentuk = vec![
        teks_kode_cadangan(&pengguna_id.to_string(), kode),
        kode.to_ascii_lowercase(),
    ];
    bentuk.extend(id_lama.map(|id| teks_kode_cadangan(id, kode)));
    bentuk
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_code_is_found_in_every_form_it_was_ever_stored_in() {
        let id = Uuid::from_u128(1);
        let bentuk = bentuk_kode_cadangan(id, Some("lama"), "abcde-fgh23");
        assert_eq!(
            bentuk,
            [
                format!("{id}:ABCDEFGH23"),
                "abcde-fgh23".into(),
                "lama:ABCDEFGH23".into()
            ]
        );
        assert!(is_kode_totp("012345") && !is_kode_totp("12345") && !is_kode_totp("12345a"));
    }
}
