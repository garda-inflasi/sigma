//! Auth invariants: email normalization & password policy.

use kernel::KernelError;

pub fn normalize_email(raw: &str) -> Result<String, KernelError> {
    let norm = raw.trim().to_ascii_lowercase();
    if norm.len() < 5 || !norm.contains('@') || norm.contains(char::is_whitespace) {
        return Err(KernelError::Validation("format email tidak valid".into()));
    }
    Ok(norm)
}

pub fn validate_password_strength(password: &str) -> Result<(), KernelError> {
    if password.chars().count() < 12 {
        return Err(KernelError::Validation(
            "kata sandi minimal 12 karakter".into(),
        ));
    }
    let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    if !(has_upper && has_lower && has_digit) {
        return Err(KernelError::Validation(
            "kata sandi wajib mengandung huruf besar, huruf kecil, dan angka".into(),
        ));
    }
    Ok(())
}
