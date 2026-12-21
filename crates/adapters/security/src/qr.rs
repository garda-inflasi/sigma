//! RFC 6238 `otpauth://` URI (RFC 4648 base32) and QR SVG/data-URI generator for MFA setup (`19`).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use kernel::KernelError;
use qrcode::QrCode;
use qrcode::render::svg;

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// RFC 4648 base32 encoding without padding (required by Google Authenticator / Authy).
pub fn encode_base32_nopad(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer: u32 = 0;
    let mut bits_left: u8 = 0;
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1F) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1F) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Build an RFC 6238 `otpauth://totp/...` URI compatible with Go `apps/api/pkg/qr`.
pub fn build_otpauth_uri(issuer: &str, account_label: &str, secret_bytes: &[u8]) -> String {
    let secret_b32 = encode_base32_nopad(secret_bytes);
    let label = format!("{issuer}:{account_label}");
    format!(
        "otpauth://totp/{}?secret={secret_b32}&issuer={}&algorithm=SHA1&digits=6&period=30",
        pct_encode(&label),
        pct_encode(issuer)
    )
}

/// Render an inline SVG QR code for the given `otpauth://` URI.
pub fn render_qr_svg(content: &str) -> Result<String, KernelError> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|e| KernelError::Internal(format!("gagal membuat QR code: {e}")))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(200, 200)
        .dark_color(svg::Color("#111827"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

/// Render a self-contained `data:image/svg+xml;base64,...` data URL suitable for `<img src=...>`.
pub fn render_qr_data_url(content: &str) -> Result<String, KernelError> {
    let svg_xml = render_qr_svg(content)?;
    Ok(format!(
        "data:image/svg+xml;base64,{}",
        STANDARD.encode(svg_xml.as_bytes())
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_and_qr_svg_render_cleanly() {
        assert_eq!(encode_base32_nopad(b"12345678901234567890"), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        let uri = build_otpauth_uri("GardaInflasi", "admin@gardainflasi.id", b"12345678901234567890");
        assert!(uri.starts_with("otpauth://totp/GardaInflasi%3Aadmin%40gardainflasi.id?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"));
        let svg_xml = render_qr_svg(&uri).unwrap();
        assert!(svg_xml.contains("<svg") && svg_xml.contains("</svg>"));
        let data_url = render_qr_data_url(&uri).unwrap();
        assert!(data_url.starts_with("data:image/svg+xml;base64,"));
    }
}
