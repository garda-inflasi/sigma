//! Profile validation invariants (E.164 phone number).

use kernel::KernelError;

/// Validate optional E.164 phone number (`+` followed by 8–15 ASCII digits).
pub fn validate_e164_phone(raw: &str) -> Result<String, KernelError> {
    let clean = raw.trim();
    if let Some(digits) = clean.strip_prefix('+')
        && (8..=15).contains(&digits.len())
        && digits.chars().all(|c| c.is_ascii_digit())
    {
        return Ok(clean.to_string());
    }
    Err(KernelError::Validation(
        "nomor telepon harus berformat E.164 (mis. +6281234567890)".into(),
    ))
}
