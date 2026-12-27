//! L4 `SecurityHeaders`: harden responses and enforce `Cache-Control: no-store` except JWKS.

use http::{HeaderMap, HeaderName, HeaderValue, header};

pub const SECURITY_HEADERS: &[(&str, &str)] = &[
    ("x-content-type-options", "nosniff"),
    ("x-frame-options", "DENY"),
    ("referrer-policy", "strict-origin-when-cross-origin"),
    ("permissions-policy", "geolocation=(), microphone=(), camera=()"),
    ("cross-origin-opener-policy", "same-origin"),
    (
        "content-security-policy",
        "default-src 'none'; frame-ancestors 'none'",
    ),
];

pub fn apply_security_headers(headers: &mut HeaderMap, is_tls: bool, allow_public_cache: bool) {
    for &(name, val) in SECURITY_HEADERS {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_static(val),
        );
    }
    if is_tls {
        headers.insert(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=63072000; includeSubDomains; preload"),
        );
    }
    // A handler that says so may let the device itself, and nobody in between, keep the answer.
    let is_private = headers.get(header::CACHE_CONTROL).is_some_and(|v| v.as_bytes().starts_with(b"private, "));
    if is_private {
        return;
    }
    if !allow_public_cache {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, no-cache, must-revalidate"),
        );
    } else if !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=300"),
        );
    }
}
