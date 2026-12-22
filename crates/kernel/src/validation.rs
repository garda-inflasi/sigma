//! Canonical OWASP ASVS L2 input validation & sanitization helpers (pure, zero I/O).
//!
//! All validators return `Result<_, KernelError::Validation>` with clear Indonesian messages
//! that never leak SQL, stack traces, or internal identifiers.

use chrono::{Datelike, NaiveDate};

use crate::error::KernelError;

/// Maximum rows allowed in a single CSV import batch.
pub const MAX_CSV_IMPORT_ROWS: usize = 500;
/// Maximum byte length allowed for CSV import payloads (1 MiB).
pub const MAX_CSV_IMPORT_BYTES: usize = 1024 * 1024;
/// Maximum items allowed in bulk CRUD endpoints.
pub const MAX_BULK_ITEMS: usize = 200;

/// Returns `true` for Unicode bidi override / isolate or zero-width characters
/// commonly abused for Trojan Source, spoofing, or filter bypass.
pub fn is_unsafe_unicode_format_char(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' // zero-width & directional marks
            | '\u{202A}'..='\u{202E}' // bidi embedding & override
            | '\u{2066}'..='\u{2069}' // bidi isolate
            | '\u{2028}'..='\u{2029}' // line/paragraph separators
            | '\u{FEFF}' // BOM / ZWNBSP
    )
}

/// Returns `true` if `s` contains disallowed control characters, DEL, or unsafe Unicode.
/// When `allow_multiline` is `true`, `\n`, `\r`, and `\t` are permitted.
pub fn reject_unsafe_chars(
    field: &str,
    s: &str,
    allow_multiline: bool,
) -> Result<(), KernelError> {
    for c in s.chars() {
        if c == '\0' {
            return Err(KernelError::Validation(format!(
                "{field} tidak boleh mengandung karakter NUL"
            )));
        }
        if is_unsafe_unicode_format_char(c) {
            return Err(KernelError::Validation(format!(
                "{field} mengandung karakter Unicode tersembunyi/pengarah yang tidak diizinkan"
            )));
        }
        let code = c as u32;
        if code <= 0x1F || code == 0x7F {
            if allow_multiline && matches!(c, '\n' | '\r' | '\t') {
                continue;
            }
            if !allow_multiline && matches!(c, '\n' | '\r') {
                return Err(KernelError::Validation(format!(
                    "{field} tidak boleh mengandung karakter baris baru (CR/LF)"
                )));
            }
            return Err(KernelError::Validation(format!(
                "{field} mengandung karakter kontrol yang tidak diizinkan"
            )));
        }
    }
    Ok(())
}

/// Reject raw HTML/script angle brackets and dangerous URI schemes in plain-text fields.
pub fn reject_markup_or_script(field: &str, s: &str) -> Result<(), KernelError> {
    if s.contains('<') || s.contains('>') {
        return Err(KernelError::Validation(format!(
            "{field} tidak boleh mengandung karakter tag HTML (< atau >)"
        )));
    }
    let lower = s.to_ascii_lowercase();
    for pat in ["javascript:", "vbscript:", "data:text/html", "data:image/svg+xml"] {
        if lower.contains(pat) {
            return Err(KernelError::Validation(format!(
                "{field} mengandung skema skrip yang tidak diizinkan"
            )));
        }
    }
    Ok(())
}

/// Trim and validate a single-line plain-text field.
pub fn normalize_single_line(
    field: &str,
    raw: &str,
    min_chars: usize,
    max_chars: usize,
) -> Result<String, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count < min_chars {
        return Err(KernelError::Validation(format!(
            "{field} minimal {min_chars} karakter"
        )));
    }
    if count > max_chars || trimmed.len() > max_chars * 4 {
        return Err(KernelError::Validation(format!(
            "{field} maksimal {max_chars} karakter"
        )));
    }
    reject_markup_or_script(field, trimmed)?;
    Ok(trimmed.to_string())
}

/// Trim and validate a multiline plain-text field (permits `\n`, `\r`, `\t`).
/// When `allow_markdown_angles` is `false`, raw `<` / `>` are rejected.
pub fn normalize_multiline(
    field: &str,
    raw: &str,
    min_chars: usize,
    max_chars: usize,
    allow_markdown_angles: bool,
) -> Result<String, KernelError> {
    reject_unsafe_chars(field, raw, true)?;
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count < min_chars {
        return Err(KernelError::Validation(format!(
            "{field} minimal {min_chars} karakter"
        )));
    }
    if count > max_chars || trimmed.len() > max_chars * 4 {
        return Err(KernelError::Validation(format!(
            "{field} maksimal {max_chars} karakter"
        )));
    }
    if allow_markdown_angles {
        let lower = trimmed.to_ascii_lowercase();
        for pat in [
            "<script",
            "<iframe",
            "<object",
            "<embed",
            "<svg",
            "javascript:",
            "vbscript:",
            "data:text/html",
            "onerror=",
            "onload=",
        ] {
            if lower.contains(pat) {
                return Err(KernelError::Validation(format!(
                    "{field} mengandung konten HTML/skrip berbahaya yang tidak diizinkan"
                )));
            }
        }
    } else {
        reject_markup_or_script(field, trimmed)?;
    }
    Ok(trimmed.to_string())
}

/// Validate a person or organization display name.
/// Allows Unicode letters/digits, space, `.`, `,`, `-`, `'`, `(`, `)`, `&`, `/`.
pub fn validate_name(field: &str, raw: &str, max_chars: usize) -> Result<String, KernelError> {
    let s = normalize_single_line(field, raw, 1, max_chars)?;
    for c in s.chars() {
        let ok = c.is_alphanumeric()
            || matches!(c, ' ' | '.' | ',' | '-' | '\'' | '(' | ')' | '&' | '/');
        if !ok {
            return Err(KernelError::Validation(format!(
                "{field} mengandung karakter '{c}' yang tidak diizinkan"
            )));
        }
    }
    Ok(s)
}

/// Validate organization/agency name (alias of `validate_name` with standard 150-char limit).
pub fn validate_org(field: &str, raw: &str) -> Result<String, KernelError> {
    validate_name(field, raw, 150)
}

/// Validate and normalize an email address (lowercase, max 254 chars, no whitespace/CRLF/HTML).
pub fn validate_email(raw: &str) -> Result<String, KernelError> {
    reject_unsafe_chars("email", raw, false)?;
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s.len() > 254 {
        return Err(KernelError::Validation(
            "email wajib diisi dan maksimal 254 karakter".into(),
        ));
    }
    if s.chars().any(|c| c.is_whitespace()) || s.contains('<') || s.contains('>') {
        return Err(KernelError::Validation("format email tidak valid".into()));
    }
    let Some((local, domain)) = s.split_once('@') else {
        return Err(KernelError::Validation("format email tidak valid".into()));
    };
    if domain.contains('@')
        || local.is_empty()
        || local.len() > 64
        || domain.len() < 3
        || !domain.contains('.')
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err(KernelError::Validation("format email tidak valid".into()));
    }
    let local_ok = local.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'+')
    });
    let domain_ok = domain.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')
    }) && domain
        .split('.')
        .all(|lbl| !lbl.is_empty() && !lbl.starts_with('-') && !lbl.ends_with('-'));
    if !local_ok || !domain_ok {
        return Err(KernelError::Validation("format email tidak valid".into()));
    }
    Ok(s)
}

/// Validate an E.164-compatible phone number (optional leading `+`, 8..=15 digits).
/// Spaces and dashes are stripped before validating.
pub fn validate_phone_e164(raw: &str) -> Result<String, KernelError> {
    reject_unsafe_chars("telepon", raw, false)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(KernelError::Validation("nomor telepon tidak boleh kosong".into()));
    }
    let mut normalized = String::with_capacity(trimmed.len());
    for (idx, c) in trimmed.chars().enumerate() {
        if c == '+' && idx == 0 {
            normalized.push('+');
        } else if c.is_ascii_digit() {
            normalized.push(c);
        } else if matches!(c, ' ' | '-') {
            continue;
        } else {
            return Err(KernelError::Validation(
                "nomor telepon hanya boleh berisi digit, spasi, '-', atau '+' di awal".into(),
            ));
        }
    }
    let digits = normalized.strip_prefix('+').unwrap_or(&normalized);
    if !(8..=15).contains(&digits.len()) {
        return Err(KernelError::Validation(
            "nomor telepon harus berisi 8 hingga 15 digit".into(),
        ));
    }
    Ok(normalized)
}

/// Validate an identifier/code matching `[A-Za-z0-9._-]` without `..` path traversal.
pub fn validate_code(
    field: &str,
    raw: &str,
    min_len: usize,
    max_len: usize,
) -> Result<String, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    if s.len() < min_len || s.len() > max_len {
        return Err(KernelError::Validation(format!(
            "{field} harus sepanjang {min_len}–{max_len} karakter"
        )));
    }
    if s.contains("..")
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(KernelError::Validation(format!(
            "{field} hanya boleh berisi huruf, angka, titik, garis bawah, atau tanda hubung"
        )));
    }
    Ok(s.to_string())
}

/// Validate administrative region code (`wilayah`/`kabupaten`/`kecamatan`: 2..=16 chars).
pub fn validate_wilayah_kode(raw: &str) -> Result<String, KernelError> {
    validate_code("kode wilayah", raw, 2, 16)
}

/// Validate commodity code (`komoditas_kode`: 1..=32 chars).
pub fn validate_komoditas_kode(raw: &str) -> Result<String, KernelError> {
    validate_code("kode komoditas", raw, 1, 32)
}

/// Validate an HTTP(S) URL rejecting credentials (`user:pass@`), CRLF, and non-http schemes.
pub fn validate_safe_url(field: &str, raw: &str, https_only: bool) -> Result<String, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    if s.is_empty() || s.len() > 2048 {
        return Err(KernelError::Validation(format!(
            "{field} harus berupa URL valid (maksimal 2048 karakter)"
        )));
    }
    if s.chars().any(|c| c.is_whitespace()) || s.contains('<') || s.contains('>') {
        return Err(KernelError::Validation(format!("{field} tidak valid")));
    }
    let lower = s.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if !https_only
        && let Some(r) = lower.strip_prefix("http://")
    {
        r
    } else {
        let scheme = if https_only { "https://" } else { "http:// atau https://" };
        return Err(KernelError::Validation(format!(
            "{field} harus menggunakan skema {scheme}"
        )));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(KernelError::Validation(format!(
            "{field} memiliki host tidak valid atau mengandung kredensial tertanam"
        )));
    }
    Ok(s.to_string())
}

/// Validate integer price in IDR within `[min_idr, max_idr]`.
pub fn validate_price_idr(price: i64, min_idr: i64, max_idr: i64) -> Result<i64, KernelError> {
    if price < min_idr || price > max_idr {
        return Err(KernelError::Validation(format!(
            "harga harus berada di rentang Rp {min_idr} hingga Rp {max_idr}"
        )));
    }
    Ok(price)
}

/// Validate finite positive floating-point value within `(0, max]`.
pub fn validate_positive_f64(field: &str, v: f64, max: f64) -> Result<f64, KernelError> {
    if !v.is_finite() || v <= 0.0 || v > max {
        return Err(KernelError::Validation(format!(
            "{field} harus berupa angka positif yang valid (maksimal {max})"
        )));
    }
    Ok(v)
}

/// Validate bounded integer value within `[min, max]`.
pub fn validate_bounded_int(
    field: &str,
    v: i64,
    min: i64,
    max: i64,
) -> Result<i64, KernelError> {
    if v < min || v > max {
        return Err(KernelError::Validation(format!(
            "{field} harus berada di rentang {min} hingga {max}"
        )));
    }
    Ok(v)
}

/// Validate an ISO-8601 date (`YYYY-MM-DD`).
pub fn validate_iso_date(field: &str, raw: &str) -> Result<NaiveDate, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
        KernelError::Validation(format!("{field} harus berformat YYYY-MM-DD"))
    })
}

/// Validate a month written `YYYY-MM` or `YYYY-MM-DD` and return its first day.
pub fn validate_month(field: &str, raw: &str) -> Result<NaiveDate, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    let tanggal = match s.len() {
        7 => NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d").ok(),
        10 => NaiveDate::parse_from_str(s, "%Y-%m-%d").ok(),
        _ => None,
    };
    tanggal
        .and_then(|d| d.with_day(1))
        .ok_or_else(|| KernelError::Validation(format!("{field} harus berformat YYYY-MM atau YYYY-MM-DD")))
}

/// Parse a decimal written by a person: `12.5` or `12,5` (a comma is the decimal mark when there is no dot), an
/// optional leading minus, and no thousands separators, blanks or exponent.
pub fn parse_decimal_text(field: &str, raw: &str) -> Result<f64, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    let angka = s.strip_prefix('-').unwrap_or(s);
    let mut bagian = angka.splitn(2, ['.', ',']);
    let utuh = bagian.next().unwrap_or("");
    let pecahan = bagian.next();
    let digit = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if !digit(utuh) || pecahan.is_some_and(|p| !digit(p)) || utuh.len() + pecahan.map_or(0, str::len) > 30 {
        return Err(KernelError::Validation(format!(
            "{field} bukan angka (pakai titik atau koma desimal, tanpa pemisah ribuan)"
        )));
    }
    s.replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| KernelError::Validation(format!("{field} bukan angka")))
}

/// Validate a date range (`start <= end`, maximum span `max_days`).
pub fn validate_date_range(
    start_raw: &str,
    end_raw: &str,
    max_days: i64,
) -> Result<(NaiveDate, NaiveDate), KernelError> {
    let start = validate_iso_date("tanggal mulai", start_raw)?;
    let end = validate_iso_date("tanggal akhir", end_raw)?;
    if start > end {
        return Err(KernelError::Validation(
            "tanggal mulai tidak boleh melebihi tanggal akhir".into(),
        ));
    }
    if (end - start).num_days() > max_days {
        return Err(KernelError::Validation(format!(
            "rentang tanggal maksimal {max_days} hari"
        )));
    }
    Ok((start, end))
}

/// Validate canonical UUID string (8-4-4-4-12 hex digits).
pub fn validate_uuid(field: &str, raw: &str) -> Result<String, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    let parts: Vec<&str> = s.split('-').collect();
    let lens = [8, 4, 4, 4, 12];
    let valid = parts.len() == 5
        && parts
            .iter()
            .zip(lens.iter())
            .all(|(p, &len)| p.len() == len && p.bytes().all(|b| b.is_ascii_hexdigit()));
    if !valid {
        return Err(KernelError::Validation(format!(
            "{field} harus berformat UUID yang valid"
        )));
    }
    Ok(s.to_ascii_lowercase())
}

/// Validate an enum string strictly against a static allowlist (case-sensitive).
pub fn validate_enum<'a>(
    field: &str,
    raw: &str,
    allowed: &[&'a str],
) -> Result<&'a str, KernelError> {
    reject_unsafe_chars(field, raw, false)?;
    let s = raw.trim();
    allowed.iter().copied().find(|&v| v == s).ok_or_else(|| {
        KernelError::Validation(format!(
            "{field} tidak valid; nilai yang diizinkan: {}",
            allowed.join(", ")
        ))
    })
}

/// Neutralize spreadsheet formula injection (OWASP / CWE-1236) on CSV export cells
/// and safely quote RFC 4180 values.
pub fn sanitize_csv_cell(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '\0' && !is_unsafe_unicode_format_char(c))
        .collect();
    let neutralized = if cleaned
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
    {
        format!("'{cleaned}")
    } else {
        cleaned
    };
    if neutralized.contains([',', ';', '"', '\n', '\r']) {
        format!("\"{}\"", neutralized.replace('"', "\"\""))
    } else {
        neutralized
    }
}

/// Returns `true` when an imported CSV cell starts with a spreadsheet formula trigger.
pub fn has_csv_formula_prefix(raw: &str) -> bool {
    let trimmed = raw.trim_start_matches(' ');
    trimmed
        .chars()
        .next()
        .is_some_and(|c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
}

/// Validate an `x-request-id` header value (`[A-Za-z0-9._-]`, 1..=128 bytes).
pub fn is_safe_request_id(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Validate Aceh latitude/longitude bounds (`lat: 1.5..=6.2`, `lng: 94.5..=98.8`).
pub fn validate_aceh_coords(lat: f64, lng: f64) -> Result<(f64, f64), KernelError> {
    if !lat.is_finite() || !lng.is_finite() || !(1.5..=6.2).contains(&lat) || !(94.5..=98.8).contains(&lng) {
        return Err(KernelError::Validation(
            "koordinat berada di luar wilayah Aceh yang valid".into(),
        ));
    }
    Ok((lat, lng))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nul_control_bidi_crlf_and_html_tags() {
        assert!(normalize_single_line("nama", "Budi\0Santoso", 1, 50).is_err());
        assert!(normalize_single_line("nama", "Budi\x07Santoso", 1, 50).is_err());
        assert!(normalize_single_line("nama", "Budi\u{202E}Evil", 1, 50).is_err());
        assert!(normalize_single_line("nama", "Budi\u{200B}Zero", 1, 50).is_err());
        assert!(normalize_single_line("nama", "Budi\r\nInject", 1, 50).is_err());
        assert!(normalize_single_line("nama", "<script>alert(1)</script>", 1, 50).is_err());
        assert!(normalize_single_line("nama", "javascript:alert(1)", 1, 50).is_err());
        assert_eq!(
            normalize_single_line("nama", "  Pasar Peunayong  ", 1, 50).unwrap(),
            "Pasar Peunayong"
        );
    }

    #[test]
    fn multiline_permits_newlines_but_blocks_scripts() {
        assert!(normalize_multiline("catatan", "Baris 1\nBaris 2", 1, 200, false).is_ok());
        assert!(normalize_multiline("catatan", "<b>bold</b>", 1, 200, false).is_err());
        assert!(normalize_multiline("isi", "## Ringkasan\n> kutipan", 1, 200, true).is_ok());
        assert!(normalize_multiline("isi", "<script>x()</script>", 1, 200, true).is_err());
    }

    #[test]
    fn validates_email_phone_code_url_uuid_enum_and_dates() {
        assert_eq!(validate_email("  Budi@GardaInflasi.ID ").unwrap(), "budi@gardainflasi.id");
        assert!(validate_email("bad@example").is_err());
        assert!(validate_email("a\r\n@b.com").is_err());

        assert_eq!(validate_phone_e164("+62 812-3456-7890").unwrap(), "+6281234567890");
        assert!(validate_phone_e164("123").is_err());
        assert!(validate_phone_e164("+62abc12345").is_err());

        assert_eq!(validate_wilayah_kode("11.71").unwrap(), "11.71");
        assert!(validate_wilayah_kode("../etc").is_err());
        assert!(validate_komoditas_kode("BERAS_01").is_ok());

        assert!(validate_safe_url("endpoint", "https://push.example.com/sub", true).is_ok());
        assert!(validate_safe_url("endpoint", "http://push.example.com/sub", true).is_err());
        assert!(validate_safe_url("endpoint", "https://user:pass@evil.com", false).is_err());
        assert!(validate_safe_url("endpoint", "javascript:alert(1)", false).is_err());

        assert!(validate_uuid("id", "550e8400-e29b-41d4-a716-446655440000").is_ok());
        assert!(validate_uuid("id", "not-a-uuid").is_err());

        assert_eq!(validate_enum("aksi", "aktifkan", &["aktifkan", "nonaktifkan"]).unwrap(), "aktifkan");
        assert!(validate_enum("aksi", "hapus_semua", &["aktifkan", "nonaktifkan"]).is_err());

        assert!(validate_date_range("2026-01-01", "2026-01-31", 90).is_ok());
        assert!(validate_date_range("2026-02-01", "2026-01-01", 90).is_err());
        assert!(validate_aceh_coords(5.5483, 95.3238).is_ok());
        assert!(validate_aceh_coords(-6.2, 106.8).is_err());
    }

    #[test]
    fn months_and_decimals_as_people_write_them() {
        let d = |y, m| NaiveDate::from_ymd_opt(y, m, 1).unwrap();
        assert_eq!(validate_month("periode", "2026-11").unwrap(), d(2026, 11));
        assert_eq!(validate_month("periode", " 2026-11-17 ").unwrap(), d(2026, 11));
        for salah in [
            "2026-13",
            "2026/11",
            "11-2026",
            "2026-11-31",
            "202611",
            "",
            "2026-1",
        ] {
            assert!(validate_month("periode", salah).is_err(), "{salah}");
        }

        assert_eq!(parse_decimal_text("x", "12.5").unwrap(), 12.5);
        assert_eq!(parse_decimal_text("x", "12,5").unwrap(), 12.5);
        assert_eq!(parse_decimal_text("x", " -0,31 ").unwrap(), -0.31);
        assert_eq!(parse_decimal_text("x", "152000").unwrap(), 152_000.0);
        for salah in [
            "1.234,5",
            "1,234.5",
            "1.234.567",
            "1 234",
            "1e5",
            "+3",
            "--1",
            ".5",
            "5.",
            "",
            "abc",
            "NaN",
            "inf",
        ] {
            assert!(parse_decimal_text("x", salah).is_err(), "{salah}");
        }
    }

    #[test]
    fn sanitizes_csv_formulas_and_request_ids() {
        assert_eq!(sanitize_csv_cell("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
        assert_eq!(sanitize_csv_cell("+1+1"), "'+1+1");
        assert_eq!(sanitize_csv_cell("-2+3"), "'-2+3");
        assert_eq!(sanitize_csv_cell("@SUM(A1:A2)"), "'@SUM(A1:A2)");
        assert_eq!(sanitize_csv_cell("Banda, Aceh"), "\"Banda, Aceh\"");
        assert!(has_csv_formula_prefix("=1+1"));
        assert!(!has_csv_formula_prefix("Budi Santoso"));

        assert!(is_safe_request_id("req-123_abc.456"));
        assert!(!is_safe_request_id("req\r\nInjected: 1"));
        assert!(!is_safe_request_id("req with space"));
        assert!(!is_safe_request_id(""));
    }
}
