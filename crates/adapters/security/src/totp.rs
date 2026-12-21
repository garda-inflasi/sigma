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
}
