//! L2 header & JSON field redaction so secrets/PII never enter structured JSON logs.

use serde_json::Value;

const REDACTED: &str = "[REDACTED]";

const SENSITIVE_HEADERS: &[&str] = &[
    "authorization",
    "cookie",
    "set-cookie",
    "x-client-key",
    "x-api-key",
    "x-csrf-token",
    "proxy-authorization",
];

const SENSITIVE_FIELDS: &[&str] = &[
    "password",
    "kata_sandi",
    "new_password",
    "old_password",
    "token",
    "access_token",
    "refresh_token",
    "id_token",
    "mfa_code",
    "otp",
    "totp",
    "backup_code",
    "kode_cadangan",
    "secret",
    "client_secret",
    "api_key",
    "jwt_secret",
    "aes_key",
    "code_verifier",
];

pub fn is_sensitive_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_HEADERS.contains(&lower.as_str())
}

pub fn is_sensitive_field(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_FIELDS
        .iter()
        .any(|s| lower == *s || lower.ends_with(&format!("_{s}")))
}

pub fn redact_header_value<'a>(name: &str, value: &'a str) -> &'a str {
    if is_sensitive_header(name) {
        REDACTED
    } else {
        value
    }
}

pub fn redact_json_value(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (k, v) in map.iter_mut() {
                if is_sensitive_field(k) {
                    *v = Value::String(REDACTED.to_string());
                } else {
                    redact_json_value(v);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_json_value(item);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_headers_and_nested_secret_fields() {
        assert_eq!(redact_header_value("Authorization", "Bearer abc"), REDACTED);
        assert_eq!(redact_header_value("X-Client-Key", "secret"), REDACTED);
        assert_eq!(redact_header_value("Cookie", "sid=1"), REDACTED);
        assert_eq!(redact_header_value("Accept", "application/json"), "application/json");

        let mut v = serde_json::json!({
            "email": "a@garda.id",
            "password": "super-secret-password",
            "nested": {
                "refresh_token": "tok-123",
                "otp": "123456",
                "client_secret": "shh"
            }
        });
        redact_json_value(&mut v);
        let serialized = v.to_string();
        assert!(!serialized.contains("super-secret-password"));
        assert!(!serialized.contains("tok-123"));
        assert!(!serialized.contains("123456"));
        assert!(!serialized.contains("shh"));
        assert!(serialized.contains("a@garda.id"));
    }
}
