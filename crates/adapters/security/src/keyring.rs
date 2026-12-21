//! AES-256-GCM keyring matching Go `apps/api/pkg/crypto/keyring.go` byte-for-byte.
//!
//! Sealed format: `"<version>:<base64_std(nonce_12 || ciphertext || tag_16)>"` (current version `"v1"`).

use std::collections::HashMap;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use kernel::KernelError;
use rand::RngCore;

pub const KEY_LENGTH: usize = 32;
pub const DEV_KEY: &str = "0123456789abcdef0123456789abcdef";
pub const KEY_VERSION: &str = "v1";
const NONCE_LEN: usize = 12;

#[derive(Clone)]
pub struct Keyring {
    current: String,
    keys: HashMap<String, [u8; KEY_LENGTH]>,
}

impl std::fmt::Debug for Keyring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keyring")
            .field("current", &self.current)
            .field("versions", &self.keys.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Keyring {
    pub fn new(current: impl Into<String>, keys: HashMap<String, Vec<u8>>) -> Result<Self, KernelError> {
        let cur = current.into();
        if !keys.contains_key(&cur) {
            return Err(KernelError::Validation(format!("kunci untuk versi '{cur}' tidak ada")));
        }
        let mut copied = HashMap::with_capacity(keys.len());
        for (ver, key) in keys {
            if ver.is_empty() || ver.contains(':') {
                return Err(KernelError::Validation(format!("versi kunci '{ver}' tidak valid")));
            }
            let arr: [u8; KEY_LENGTH] = key
                .try_into()
                .map_err(|_| KernelError::Validation(format!("kunci '{ver}' harus tepat 32 byte")))?;
            copied.insert(ver, arr);
        }
        Ok(Self {
            current: cur,
            keys: copied,
        })
    }

    pub fn from_env(aes_key: &str, is_production: bool) -> Result<Self, KernelError> {
        let effective = match (aes_key.is_empty(), is_production) {
            (true, true) => return Err(KernelError::Validation("AES_KEY wajib diisi di produksi".into())),
            (true, false) => DEV_KEY,
            (false, true) if aes_key == DEV_KEY => {
                return Err(KernelError::Validation("AES_KEY contoh dev tidak boleh dipakai di produksi".into()));
            }
            (false, _) => aes_key,
        };
        let mut map = HashMap::new();
        map.insert(KEY_VERSION.to_string(), effective.as_bytes().to_vec());
        Self::new(KEY_VERSION, map)
    }

    /// Seal plaintext into `"v1:<base64(nonce || ciphertext || tag)>"` (identical to Go `Keyring.Seal`).
    pub fn seal(&self, plaintext: &str) -> Result<String, KernelError> {
        let key = &self.keys[&self.current];
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| KernelError::Internal(format!("init AES-GCM: {e}")))?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ct = cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| KernelError::Internal(format!("encrypt AES-GCM: {e}")))?;

        let mut combined = Vec::with_capacity(NONCE_LEN + ct.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ct);
        Ok(format!("{}:{}", self.current, BASE64_STD.encode(combined)))
    }

    /// Open a value produced by Go `Keyring.Seal` or Rust `Keyring::seal`.
    pub fn open(&self, sealed: &str) -> Result<String, KernelError> {
        let Some((ver, body)) = sealed.split_once(':') else {
            return Err(KernelError::Validation("data tidak bersegel".into()));
        };
        let key = self
            .keys
            .get(ver)
            .ok_or_else(|| KernelError::Validation(format!("versi kunci '{ver}' tidak dikenal")))?;
        let raw = BASE64_STD
            .decode(body)
            .map_err(|e| KernelError::Validation(format!("base64 tidak valid: {e}")))?;
        if raw.len() < NONCE_LEN {
            return Err(KernelError::Validation("ciphertext terlalu pendek".into()));
        }
        let (nonce_bytes, ct) = raw.split_at(NONCE_LEN);
        let cipher = Aes256Gcm::new_from_slice(key)
            .map_err(|e| KernelError::Internal(format!("init AES-GCM: {e}")))?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(nonce_bytes), ct)
            .map_err(|_| KernelError::Validation("gagal membuka segel data".into()))?;
        String::from_utf8(plaintext)
            .map_err(|e| KernelError::Validation(format!("plaintext bukan UTF-8: {e}")))
    }

    pub fn is_sealed(&self, value: &str) -> bool {
        value
            .split_once(':')
            .is_some_and(|(ver, _)| self.keys.contains_key(ver))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyring_seals_opens_and_rejects_dev_key_in_production() {
        assert!(Keyring::from_env("", true).is_err());
        assert!(Keyring::from_env(DEV_KEY, true).is_err());
        let kr = Keyring::from_env("", false).unwrap();
        let sealed = kr.seal("JBSWY3DPEHPK3PXP").unwrap();
        assert!(sealed.starts_with("v1:"));
        assert!(kr.is_sealed(&sealed));
        assert_eq!(kr.open(&sealed).unwrap(), "JBSWY3DPEHPK3PXP");
    }
}
