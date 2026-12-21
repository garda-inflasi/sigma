//! UU PDP PII masking helpers matching Go `apps/api/pkg/pii/pii.go` and Web `mask.ts`.

/// Mask phone number keeping first 3 and last 3 characters (e.g. `+6281234567890` -> `+62********890`).
/// Empty stays empty; strings of 6 characters or fewer are completely masked.
pub fn mask_phone(phone: &str) -> String {
    let chars: Vec<char> = phone.chars().collect();
    let n = chars.len();
    if n == 0 {
        return String::new();
    }
    const HEAD: usize = 3;
    const TAIL: usize = 3;
    if n <= HEAD + TAIL {
        return "*".repeat(n);
    }
    let mut out = String::with_capacity(phone.len());
    out.extend(&chars[..HEAD]);
    out.extend(std::iter::repeat_n('*', n - HEAD - TAIL));
    out.extend(&chars[n - TAIL..]);
    out
}

/// Mask email local part keeping first character and full domain (e.g. `budi@gardainflasi.id` -> `b***@gardainflasi.id`).
pub fn mask_email(email: &str) -> String {
    let trimmed = email.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return "***".to_string();
    };
    let mut chars = local.chars();
    let first = match chars.next() {
        Some(c) => c,
        None => return format!("***@{domain}"),
    };
    format!("{first}***@{domain}")
}

/// Mask NIK / national ID number keeping last 4 characters (e.g. `1171012345678901` -> `************8901`).
pub fn mask_nik(id_number: &str) -> String {
    let chars: Vec<char> = id_number.trim().chars().collect();
    let n = chars.len();
    if n == 0 {
        return String::new();
    }
    if n <= 4 {
        return "*".repeat(n);
    }
    let mut out = String::with_capacity(n);
    out.extend(std::iter::repeat_n('*', n - 4));
    out.extend(&chars[n - 4..]);
    out
}

/// Partially mask an IPv4 or IPv6 address for non-admin logs/exports (`192.168.10.5` -> `192.168.x.x`).
pub fn mask_ip_partial(ip: &str) -> String {
    let trimmed = ip.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('.') && !trimmed.contains(':') {
        let mut parts = trimmed.split('.');
        if let (Some(a), Some(b), Some(_), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
        {
            return format!("{a}.{b}.x.x");
        }
    }
    if trimmed.contains(':') {
        let segs: Vec<&str> = trimmed.split(':').collect();
        if segs.len() >= 2 {
            return format!("{}:{}:*", segs[0], segs[1]);
        }
    }
    "x.x.x.x".to_string()
}

/// Show only the last 4 characters of a token or secret hint (e.g. `abcd...wxyz` -> `****wxyz`).
pub fn mask_token_hint(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    let n = chars.len();
    if n == 0 {
        return String::new();
    }
    if n <= 4 {
        return "****".to_string();
    }
    let tail: String = chars[n - 4..].iter().collect();
    format!("****{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_phone_identically_to_go_pkg_pii() {
        assert_eq!(mask_phone(""), "");
        assert_eq!(mask_phone("123456"), "******");
        assert_eq!(mask_phone("+6281234567890"), "+62********890");
    }

    #[test]
    fn masks_email_nik_ip_and_token_hint() {
        assert_eq!(mask_email(""), "");
        assert_eq!(mask_email("budi@gardainflasi.id"), "b***@gardainflasi.id");
        assert_eq!(mask_email("a@b.id"), "a***@b.id");
        assert_eq!(mask_email("not-an-email"), "***");

        assert_eq!(mask_nik(""), "");
        assert_eq!(mask_nik("1234"), "****");
        assert_eq!(mask_nik("1171012345678901"), "************8901");

        assert_eq!(mask_ip_partial("192.168.10.5"), "192.168.x.x");
        assert_eq!(mask_ip_partial("2001:db8:85a3::1"), "2001:db8:*");
        assert_eq!(mask_ip_partial(""), "");

        assert_eq!(mask_token_hint(""), "");
        assert_eq!(mask_token_hint("abcd"), "****");
        assert_eq!(mask_token_hint("sk-123456wxyz"), "****wxyz");
    }
}
