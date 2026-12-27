use crate::domain::error::SdkError;

/// The officer as the server knows them.
#[derive(Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub email: String,
    /// With country code, `+62…`.
    pub phone: Option<String>,
    pub role: String,
    pub regency_code: Option<String>,
    pub regency_name: Option<String>,
    /// Shown as they are; the server enforces them.
    pub permissions: Vec<String>,
    pub is_two_factor_on: bool,
    /// The account may not turn it off.
    pub is_two_factor_required: bool,
    pub backup_codes_left: Option<i64>,
}

impl std::fmt::Debug for Profile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Profile")
    }
}

impl Profile {
    pub fn may_record(&self) -> bool {
        self.permissions
            .iter()
            .any(|permission| permission == "harga.input")
    }
}

pub fn checked_name(name: &str) -> Result<String, SdkError> {
    let name = name.trim();
    if (3..=100).contains(&name.chars().count()) {
        Ok(name.to_owned())
    } else {
        Err(SdkError::invalid_input("Nama 3 sampai 100 karakter."))
    }
}

/// The digits after `+62`, with spaces or dashes. Empty stays empty, which removes the number.
pub fn checked_phone(digits: &str) -> Result<String, SdkError> {
    let digits: String = digits
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\u{a0}'))
        .collect();
    if digits.is_empty() {
        return Ok(digits);
    }
    let is_number = (8..=13).contains(&digits.len())
        && digits.bytes().all(|c| c.is_ascii_digit())
        && !digits.starts_with('0');
    if is_number {
        Ok(format!("+62{digits}"))
    } else {
        Err(SdkError::invalid_input("Nomor terlihat belum lengkap"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_number_follows_the_country_code() {
        assert_eq!(checked_phone("812-6677 4410").unwrap(), "+6281266774410");
        assert_eq!(checked_phone(" ").unwrap(), "");
        for digits in [
            "0812667744",
            "8126677",
            "81234567890123",
            "+62812667744",
            "8126677x4",
        ] {
            assert!(checked_phone(digits).is_err(), "{digits}");
        }
    }

    #[test]
    fn a_name_is_measured_in_characters() {
        assert!(checked_name("é").is_err() && checked_name(" ab ").is_err());
        assert!(checked_name(&"é".repeat(100)).is_ok() && checked_name(&"a".repeat(101)).is_err());
    }
}
