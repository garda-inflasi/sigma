//! RFC 6238 TOTP generator & verifier (HMAC-SHA1, 6 digits, 30-second step).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use sha1::Sha1;

use crate::constant_time_eq;

type HmacSha1 = Hmac<Sha1>;

pub const TOTP_STEP_SECS: i64 = 30;

/// Compute the 6-digit TOTP code for `secret_bytes` at time step `counter`.
pub fn hotp_code(secret_bytes: &[u8], counter: u64) -> String {
    let mut mac = HmacSha1::new_from_slice(secret_bytes).expect("HMAC-SHA1 accepts any key");
    mac.update(&counter.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let offset = (hash[19] & 0x0f) as usize;
    let bin = ((u32::from(hash[offset]) & 0x7f) << 24)
        | (u32::from(hash[offset + 1]) << 16)
        | (u32::from(hash[offset + 2]) << 8)
        | u32::from(hash[offset + 3]);
    format!("{:06}", bin % 1_000_000)
}

/// Verify a 6-digit TOTP code allowing `±1` step skew and rejecting replay (`step <= last_step`).
pub fn verify_totp(secret_bytes: &[u8], code: &str, unix_secs: i64, last_step: i64) -> Option<i64> {
    let current = unix_secs / TOTP_STEP_SECS;
    for delta in [-1_i64, 0, 1] {
        let step = current + delta;
        if step <= last_step || step < 0 {
            continue;
        }
        let expected = hotp_code(secret_bytes, step as u64);
        if constant_time_eq(expected.as_bytes(), code.trim().as_bytes()) {
            return Some(step);
        }
    }
    None
}

/// Decode the text inside a sealed `pengguna.mfa_secret` into raw key bytes.
///
/// Two formats are stored: accounts enrolled on the former Go API hold unpadded base32 (the string typed
/// into the authenticator app), accounts enrolled here hold padded base64 (`encode_secret_b64`). Base32
/// text is also valid base64, so it must be recognised first; a 20-byte secret in base64 always ends in
/// `=`, which keeps the two apart.
pub fn decode_stored_secret(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    decode_base32_nopad(text).or_else(|| STANDARD.decode(text).ok())
}

fn decode_base32_nopad(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut buffer = 0_u32;
    let mut bits = 0_u8;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u32::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Encode raw secret bytes using standard base64 (helper for tests/fixtures).
pub fn encode_secret_b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totp_verifies_current_step_and_blocks_replay() {
        let secret = b"12345678901234567890";
        let now = 1_700_000_010;
        let step = now / TOTP_STEP_SECS;
        let code = hotp_code(secret, step as u64);
        assert_eq!(verify_totp(secret, &code, now, 0), Some(step));
        // Replay on same step MUST be rejected.
        assert_eq!(verify_totp(secret, &code, now, step), None);
    }

    #[test]
    fn stored_secret_opens_in_both_formats() {
        let secret = b"12345678901234567890".to_vec();
        // Go API: unpadded base32, 32 characters.
        assert_eq!(decode_stored_secret("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"), Some(secret.clone()));
        // This API: padded base64.
        assert_eq!(decode_stored_secret(&encode_secret_b64(&secret)), Some(secret));
        // Every byte value survives both encodings.
        for start in 0..=255_u8 {
            let raw: Vec<u8> = (0..20).map(|i| start.wrapping_add(i * 13)).collect();
            assert_eq!(decode_stored_secret(&crate::qr::encode_base32_nopad(&raw)), Some(raw.clone()));
            assert_eq!(decode_stored_secret(&encode_secret_b64(&raw)), Some(raw));
        }
        assert_eq!(decode_stored_secret(""), None);
        assert_eq!(decode_stored_secret("bukan rahasia!"), None);
    }

    #[test]
    fn code_from_a_go_enrolled_secret_is_accepted() {
        // RFC 6238 appendix B: T = 59 s gives 94287082, last six digits 287082.
        let secret = decode_stored_secret("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").unwrap();
        assert_eq!(verify_totp(&secret, "287082", 59, 0), Some(1));
    }
}
