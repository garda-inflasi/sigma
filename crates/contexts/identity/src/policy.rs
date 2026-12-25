//! Pure authentication policies: password limits, E.164 normalization, forced-flag allowlists.

use kernel::KernelError;

/// bcrypt silently truncates input beyond 72 bytes.
pub const MAX_BCRYPT_BYTES: usize = 72;
pub const MIN_PASSWORD_LEN: usize = 8;
pub const MAX_LOGIN_FAILURES: u32 = 5;
pub const LOCKOUT_DURATION_SECS: i64 = 15 * 60;

/// Paths permitted when `wajib_ganti_password = true`.
pub const PASSWORD_CHANGE_ALLOWLIST_PATHS: &[&str] = &[
    "/v1/auth/me",
    "/v1/auth/change-password",
    "/v1/auth/ganti-password",
    "/v1/auth/logout",
    "/v1/auth/logout-all",
    "/v1/auth/refresh",
];

/// Paths permitted when `wajib_setup_mfa = true`.
pub const MFA_ALLOWLIST_PATHS: &[&str] = &[
    "/v1/auth/me",
    "/v1/auth/mfa/setup",
    "/v1/auth/mfa/verify",
    "/v1/auth/mfa/validate",
    "/v1/auth/change-password",
    "/v1/auth/ganti-password",
    "/v1/auth/logout",
    "/v1/auth/logout-all",
    "/v1/auth/refresh",
];

pub fn validate_password_policy(password: &str) -> Result<(), KernelError> {
    if password.len() < MIN_PASSWORD_LEN {
        return Err(KernelError::Validation(format!(
            "kata sandi minimal {MIN_PASSWORD_LEN} karakter"
        )));
    }
    if password.len() > MAX_BCRYPT_BYTES {
        return Err(KernelError::Validation(format!(
            "kata sandi maksimal {MAX_BCRYPT_BYTES} byte"
        )));
    }
    let has_upper = password.chars().any(|c| c.is_ascii_uppercase());
    let has_lower = password.chars().any(|c| c.is_ascii_lowercase());
    let has_digit = password.chars().any(|c| c.is_ascii_digit());
    if !(has_upper && has_lower && has_digit) {
        return Err(KernelError::Validation(
            "kata sandi harus mengandung huruf besar, huruf kecil, dan angka".into(),
        ));
    }
    Ok(())
}

/// Normalize Indonesian phone numbers to E.164 (`+62...`).
pub fn normalize_phone_e164(raw: &str) -> Result<String, KernelError> {
    let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return Err(KernelError::Validation("nomor telepon kosong".into()));
    }
    let normalized = if let Some(rest) = digits.strip_prefix("62") {
        format!("+62{rest}")
    } else if let Some(rest) = digits.strip_prefix('0') {
        format!("+62{rest}")
    } else if raw.trim_start().starts_with('+') {
        format!("+{digits}")
    } else {
        format!("+62{digits}")
    };
    if normalized.len() < 10 || normalized.len() > 16 {
        return Err(KernelError::Validation("panjang nomor telepon tidak valid".into()));
    }
    Ok(normalized)
}

pub fn is_allowed_during_password_change(path: &str) -> bool {
    PASSWORD_CHANGE_ALLOWLIST_PATHS.contains(&path)
}

/// While impersonating, nobody may change credentials (password, MFA, sessions, profile) or rights (users,
/// roles, impersonation settings). Reading and `/v1/auth/impersonation/*` (stop, switch) stay open.
pub fn is_forbidden_during_impersonation(method: &str, path: &str) -> bool {
    let changes = matches!(method, "POST" | "PUT" | "PATCH" | "DELETE");
    let under = |prefix: &str| path.strip_prefix(prefix).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    under("/v1/admin/impersonation")
        || changes
            && (matches!(path, "/v1/auth/me" | "/v1/auth/change-password" | "/v1/auth/logout-all")
                || ["/v1/auth/mfa", "/v1/auth/sessions", "/v1/users", "/v1/roles"].iter().any(|p| under(p))
                || under("/admin/v1/users")
                || under("/admin/v1/roles"))
}

pub fn is_allowed_during_mfa_setup(path: &str) -> bool {
    MFA_ALLOWLIST_PATHS.contains(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_policy_enforces_length_bcrypt_limit_and_complexity() {
        assert!(validate_password_policy("Short1").is_err());
        assert!(validate_password_policy("alllowercase1").is_err());
        assert!(validate_password_policy("ALLUPPERCASE1").is_err());
        assert!(validate_password_policy("NoDigitsHere").is_err());
        assert!(validate_password_policy(&format!("Aa1{}", "x".repeat(70))).is_err());
        assert!(validate_password_policy("GardaInflasi2026").is_ok());
    }

    #[test]
    fn phone_normalizes_indonesian_formats_to_e164() {
        assert_eq!(normalize_phone_e164("0812-3456-7890").unwrap(), "+6281234567890");
        assert_eq!(normalize_phone_e164("6281234567890").unwrap(), "+6281234567890");
        assert_eq!(normalize_phone_e164("+62 812 3456 7890").unwrap(), "+6281234567890");
        assert!(normalize_phone_e164("123").is_err());
    }

    #[test]
    fn forced_flag_allowlists_block_general_endpoints() {
        assert!(is_allowed_during_password_change("/v1/auth/logout"));
        assert!(is_allowed_during_password_change("/v1/auth/change-password"));
        assert!(!is_allowed_during_password_change("/v1/users"));
        for (method, path) in [
            ("POST", "/v1/auth/mfa/setup"),
            ("PATCH", "/v1/auth/me"),
            ("DELETE", "/v1/auth/sessions/x"),
            ("PATCH", "/v1/users/x"),
            ("GET", "/v1/admin/impersonation/policy"),
        ] {
            assert!(is_forbidden_during_impersonation(method, path), "{method} {path}");
        }
        for (method, path) in [
            ("GET", "/v1/auth/me"),
            ("GET", "/v1/users"),
            ("POST", "/v1/auth/logout"),
            ("POST", "/v1/auth/impersonation/stop"),
            ("POST", "/v1/harga"),
        ] {
            assert!(!is_forbidden_during_impersonation(method, path), "{method} {path}");
        }
        assert!(is_allowed_during_mfa_setup("/v1/auth/mfa/setup"));
        assert!(!is_allowed_during_mfa_setup("/v1/audit"));
    }
}
