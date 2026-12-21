//! WebPush (RFC 8292 VAPID ES256 + RFC 8291 `aes128gcm`) adapter with automatic
//! cleanup of expired push subscriptions (`404 Not Found` / `410 Gone`).
//!
//! Reads the same environment variables as Go `apps/api/internal/ews/notifikasi/adapters.go`:
//! - `VAPID_PUBLIC_KEY` (uncompressed P-256 point, 65 bytes, base64url no-pad)
//! - `VAPID_PRIVATE_KEY` (raw P-256 scalar, 32 bytes, base64url no-pad; wrapped in `SecretString`)
//! - `VAPID_SUBJECT` (e.g. `mailto:ews@garda.example.id`)

use std::net::IpAddr;
use std::time::Duration;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use hkdf::Hkdf;
use kernel::{KernelError, SecretString};
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use url::Url;

/// Stored browser PushSubscription record (`langganan_push` table).
#[derive(Clone, Serialize, Deserialize)]
pub struct PushSubscription {
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

impl std::fmt::Debug for PushSubscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PushSubscription")
            .field("endpoint", &self.endpoint)
            .field("p256dh", &"[REDACTED]")
            .field("auth", &"[REDACTED]")
            .finish()
    }
}

/// VAPID key configuration matching Go `VAPIDFromEnv`.
#[derive(Clone)]
pub struct VapidConfig {
    pub public_key: String,
    pub private_key: SecretString,
    pub subject: String,
}

impl std::fmt::Debug for VapidConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VapidConfig")
            .field("public_key", &self.public_key)
            .field("private_key", &"[REDACTED]")
            .field("subject", &self.subject)
            .finish()
    }
}

impl VapidConfig {
    pub fn from_env() -> Option<Self> {
        let public_key = std::env::var("VAPID_PUBLIC_KEY").ok()?.trim().to_string();
        let private_key = std::env::var("VAPID_PRIVATE_KEY").ok()?.trim().to_string();
        let subject = std::env::var("VAPID_SUBJECT")
            .unwrap_or_else(|_| "mailto:ews@garda-inflasi.id".into())
            .trim()
            .to_string();
        if public_key.is_empty() || private_key.is_empty() {
            return None;
        }
        Some(Self {
            public_key,
            private_key: SecretString::new(private_key),
            subject,
        })
    }
}

/// Generate a fresh P-256 VAPID keypair (base64url no-pad) suitable for tests/CLI provisioning.
pub fn generate_vapid_keypair() -> Result<(String, String), KernelError> {
    let rng = SystemRandom::new();
    let mut priv_bytes = [0u8; 32];
    rng.fill(&mut priv_bytes)
        .map_err(|_| KernelError::Internal("gagal mengisi entropy VAPID".into()))?;
    // Derive the uncompressed public point via ring ECDH keypair helper.
    let eph = EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
        .map_err(|_| KernelError::Internal("gagal membangkitkan kunci P-256".into()))?;
    let _ = eph;
    // PKCS#8 generation yields exact scalar + uncompressed public point compatible with RFC 8292.
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
        .map_err(|_| KernelError::Internal("gagal membangkitkan VAPID PKCS#8".into()))?;
    let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
        .map_err(|_| KernelError::Internal("gagal memuat VAPID PKCS#8".into()))?;
    let pub_b64 = URL_SAFE_NO_PAD.encode(pair.public_key().as_ref());
    // In SEC1/PKCS#8 v1 for P-256, the 32-byte raw scalar sits immediately after `04 20` (bytes 36..68 in ring output).
    let raw = pkcs8.as_ref();
    let scalar = raw
        .windows(34)
        .find(|w| w[0] == 0x04 && w[1] == 0x20)
        .map(|w| &w[2..34])
        .ok_or_else(|| KernelError::Internal("struktur PKCS#8 P-256 tidak dikenali".into()))?;
    let priv_b64 = URL_SAFE_NO_PAD.encode(scalar);
    Ok((pub_b64, priv_b64))
}

/// Port for listing active subscriptions and removing expired (`404`/`410`) endpoints.
#[async_trait]
pub trait PushSubscriptionStore: Send + Sync {
    async fn delete_expired_subscription(&self, endpoint: &str) -> Result<(), KernelError>;
}

/// Outcome of a single WebPush delivery attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushOutcome {
    Delivered,
    ExpiredRemoved,
    Failed(String),
}

/// Aggregated report for sending a notification to multiple subscriptions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushDeliveryReport {
    pub sent: usize,
    pub expired_removed: usize,
    pub failed: usize,
}

/// SSRF guard for WebPush endpoint URLs (HTTPS required, private/loopback/metadata blocked).
pub fn validate_push_endpoint(raw: &str, allow_insecure_loopback: bool) -> Result<Url, KernelError> {
    let url = Url::parse(raw)
        .map_err(|e| KernelError::Validation(format!("URL push endpoint tidak valid: {e}")))?;
    match url.scheme() {
        "https" => {}
        "http" if allow_insecure_loopback => {
            let host = url.host_str().unwrap_or("");
            if host != "127.0.0.1" && host != "localhost" && host != "::1" {
                return Err(KernelError::Validation(
                    "HTTP push endpoint hanya diizinkan pada loopback untuk pengujian".into(),
                ));
            }
            return Ok(url);
        }
        _ => {
            return Err(KernelError::Validation(
                "push endpoint wajib menggunakan HTTPS".into(),
            ));
        }
    }
    let Some(host) = url.host_str() else {
        return Err(KernelError::Validation("push endpoint tanpa host".into()));
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost"
        || lower.ends_with(".local")
        || lower == "metadata.google.internal"
    {
        return Err(KernelError::Validation(
            "push endpoint menuju host internal ditolak (SSRF guard)".into(),
        ));
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_broadcast()
                    || v4.is_unspecified()
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
            }
        };
        if blocked {
            return Err(KernelError::Validation(
                "push endpoint menuju IP privat/loopback/link-local ditolak (SSRF guard)".into(),
            ));
        }
    }
    Ok(url)
}

/// WebPush VAPID sender using `reqwest` + `ring` (ES256 JWT + RFC 8291 `aes128gcm` encryption).
#[derive(Clone)]
pub struct WebPushAdapter {
    cfg: Option<VapidConfig>,
    client: reqwest::Client,
    ttl_secs: u32,
    allow_insecure_loopback: bool,
}

impl std::fmt::Debug for WebPushAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebPushAdapter")
            .field("configured", &self.cfg.is_some())
            .field("ttl_secs", &self.ttl_secs)
            .finish()
    }
}

impl WebPushAdapter {
    pub fn new(cfg: Option<VapidConfig>) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("reqwest client build");
        Self {
            cfg,
            client,
            ttl_secs: 3600,
            allow_insecure_loopback: false,
        }
    }

    pub fn from_env() -> Self {
        Self::new(VapidConfig::from_env())
    }

    /// Test-only helper enabling `http://127.0.0.1` mock push endpoints.
    pub fn with_insecure_loopback_for_tests(mut self) -> Self {
        self.allow_insecure_loopback = true;
        self
    }

    pub fn is_configured(&self) -> bool {
        self.cfg.is_some()
    }

    pub fn public_key(&self) -> Option<&str> {
        self.cfg.as_ref().map(|c| c.public_key.as_str())
    }

    /// Sign an RFC 8292 ES256 VAPID JWT bound to the endpoint origin.
    pub fn build_vapid_header(&self, endpoint: &Url) -> Result<String, KernelError> {
        let cfg = self
            .cfg
            .as_ref()
            .ok_or_else(|| KernelError::Internal("VAPID belum dikonfigurasi".into()))?;
        let priv_bytes = URL_SAFE_NO_PAD
            .decode(cfg.private_key.expose())
            .map_err(|e| KernelError::Internal(format!("VAPID_PRIVATE_KEY base64url invalid: {e}")))?;
        let pub_bytes = URL_SAFE_NO_PAD
            .decode(&cfg.public_key)
            .map_err(|e| KernelError::Internal(format!("VAPID_PUBLIC_KEY base64url invalid: {e}")))?;
        let key_pair = EcdsaKeyPair::from_private_key_and_public_key(
            &ECDSA_P256_SHA256_FIXED_SIGNING,
            &priv_bytes,
            &pub_bytes,
            &SystemRandom::new(),
        )
        .map_err(|_| KernelError::Internal("pasangan kunci VAPID P-256 tidak valid".into()))?;

        let aud = endpoint.origin().ascii_serialization();
        let exp = Utc::now().timestamp() + 12 * 3600;
        let header_b64 = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({
            "aud": aud,
            "exp": exp,
            "sub": cfg.subject,
        });
        let claims_b64 = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&claims)
                .map_err(|e| KernelError::Internal(format!("encode VAPID claims gagal: {e}")))?,
        );
        let signing_input = format!("{header_b64}.{claims_b64}");
        let rng = SystemRandom::new();
        let sig = key_pair
            .sign(&rng, signing_input.as_bytes())
            .map_err(|_| KernelError::Internal("gagal menandatangani JWT VAPID".into()))?;
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.as_ref());
        Ok(format!(
            "vapid t={signing_input}.{sig_b64}, k={}",
            cfg.public_key
        ))
    }

    /// Encrypt payload per RFC 8291 (`aes128gcm` content coding).
    pub fn encrypt_payload(
        plaintext: &[u8],
        ua_p256dh_b64: &str,
        ua_auth_b64: &str,
    ) -> Result<Vec<u8>, KernelError> {
        let ua_public = URL_SAFE_NO_PAD
            .decode(ua_p256dh_b64)
            .map_err(|e| KernelError::Validation(format!("p256dh base64url invalid: {e}")))?;
        let auth_secret = URL_SAFE_NO_PAD
            .decode(ua_auth_b64)
            .map_err(|e| KernelError::Validation(format!("auth secret base64url invalid: {e}")))?;
        if ua_public.len() != 65 || auth_secret.len() != 16 {
            return Err(KernelError::Validation(
                "panjang kunci push subscription tidak valid (butuh 65B p256dh & 16B auth)".into(),
            ));
        }

        let rng = SystemRandom::new();
        let mut salt = [0u8; 16];
        rng.fill(&mut salt)
            .map_err(|_| KernelError::Internal("gagal membangkitkan salt push".into()))?;

        let as_priv = EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng)
            .map_err(|_| KernelError::Internal("gagal membangkitkan ephemeral key ECDH".into()))?;
        let as_pub = as_priv
            .compute_public_key()
            .map_err(|_| KernelError::Internal("gagal menghitung public key ECDH".into()))?;
        let as_pub_bytes = as_pub.as_ref().to_vec();

        let peer = UnparsedPublicKey::new(&agreement::ECDH_P256, &ua_public);
        let ikm = agreement::agree_ephemeral(as_priv, &peer, |shared| {
            let mut key_info = Vec::with_capacity(14 + 65 + 65);
            key_info.extend_from_slice(b"WebPush: info\x00");
            key_info.extend_from_slice(&ua_public);
            key_info.extend_from_slice(&as_pub_bytes);
            let hk = Hkdf::<Sha256>::new(Some(&auth_secret), shared);
            let mut out = [0u8; 32];
            hk.expand(&key_info, &mut out)
                .map_err(|_| KernelError::Internal("HKDF IKM expand gagal".into()))?;
            Ok::<[u8; 32], KernelError>(out)
        })
        .map_err(|_| KernelError::Validation("ECDH agreement dengan p256dh klien gagal".into()))??;

        let hk_cek = Hkdf::<Sha256>::new(Some(&salt), &ikm);
        let mut cek = [0u8; 16];
        hk_cek
            .expand(b"Content-Encoding: aes128gcm\x00", &mut cek)
            .map_err(|_| KernelError::Internal("HKDF CEK gagal".into()))?;
        let mut nonce_bytes = [0u8; 12];
        hk_cek
            .expand(b"Content-Encoding: nonce\x00", &mut nonce_bytes)
            .map_err(|_| KernelError::Internal("HKDF nonce gagal".into()))?;

        // RFC 8188 last-record delimiter 0x02.
        let mut padded = Vec::with_capacity(plaintext.len() + 1);
        padded.extend_from_slice(plaintext);
        padded.push(0x02);

        let cipher = Aes128Gcm::new_from_slice(&cek)
            .map_err(|_| KernelError::Internal("AES-128-GCM init gagal".into()))?;
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce_bytes), padded.as_ref())
            .map_err(|_| KernelError::Internal("enkripsi payload WebPush gagal".into()))?;

        // RFC 8188 header: salt(16) || rs(4, BE=4096) || idlen(1=65) || as_pub(65) || ciphertext
        let mut body = Vec::with_capacity(16 + 4 + 1 + as_pub_bytes.len() + ciphertext.len());
        body.extend_from_slice(&salt);
        body.extend_from_slice(&4096u32.to_be_bytes());
        body.push(as_pub_bytes.len() as u8);
        body.extend_from_slice(&as_pub_bytes);
        body.extend_from_slice(&ciphertext);
        Ok(body)
    }

    /// Send a single encrypted WebPush notification and delete the subscription automatically
    /// if the push service returns `404 Not Found` or `410 Gone`.
    pub async fn send_to_subscription(
        &self,
        sub: &PushSubscription,
        payload: &[u8],
        store: &dyn PushSubscriptionStore,
    ) -> PushOutcome {
        let Some(_) = &self.cfg else {
            return PushOutcome::Failed("VAPID belum dikonfigurasi".into());
        };
        let url = match validate_push_endpoint(&sub.endpoint, self.allow_insecure_loopback) {
            Ok(u) => u,
            Err(e) => return PushOutcome::Failed(e.to_string()),
        };
        let auth_hdr = match self.build_vapid_header(&url) {
            Ok(h) => h,
            Err(e) => return PushOutcome::Failed(e.to_string()),
        };
        let body = match Self::encrypt_payload(payload, &sub.p256dh, &sub.auth) {
            Ok(b) => b,
            Err(e) => return PushOutcome::Failed(e.to_string()),
        };

        let resp = match self
            .client
            .post(url)
            .header("Authorization", auth_hdr)
            .header("Content-Encoding", "aes128gcm")
            .header("Content-Type", "application/octet-stream")
            .header("TTL", self.ttl_secs.to_string())
            .header("Urgency", "high")
            .body(body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return PushOutcome::Failed(format!("gagal menghubungi layanan push: {e}")),
        };

        let status = resp.status();
        if status.is_success() {
            PushOutcome::Delivered
        } else if status.as_u16() == 404 || status.as_u16() == 410 {
            if let Err(e) = store.delete_expired_subscription(&sub.endpoint).await {
                tracing::warn!(
                    endpoint = %sub.endpoint,
                    status = status.as_u16(),
                    error = %e,
                    "gagal menghapus langganan WebPush kadaluwarsa"
                );
                return PushOutcome::Failed(format!("cleanup 404/410 gagal: {e}"));
            }
            tracing::info!(
                endpoint = %sub.endpoint,
                status = status.as_u16(),
                "langganan WebPush kadaluwarsa dihapus otomatis"
            );
            PushOutcome::ExpiredRemoved
        } else {
            PushOutcome::Failed(format!("layanan push mengembalikan HTTP {}", status.as_u16()))
        }
    }

    /// Broadcast a notification payload to all provided subscriptions, aggregating outcomes.
    pub async fn send_batch(
        &self,
        subs: &[PushSubscription],
        payload: &[u8],
        store: &dyn PushSubscriptionStore,
    ) -> PushDeliveryReport {
        let mut report = PushDeliveryReport::default();
        for sub in subs {
            match self.send_to_subscription(sub, payload, store).await {
                PushOutcome::Delivered => report.sent += 1,
                PushOutcome::ExpiredRemoved => report.expired_removed += 1,
                PushOutcome::Failed(_) => report.failed += 1,
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use tokio::net::TcpListener;

    #[derive(Default)]
    struct FakeStore {
        deleted: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl PushSubscriptionStore for FakeStore {
        async fn delete_expired_subscription(&self, endpoint: &str) -> Result<(), KernelError> {
            self.deleted.lock().unwrap().push(endpoint.to_string());
            Ok(())
        }
    }

    fn make_client_subscription(endpoint: &str) -> PushSubscription {
        let rng = SystemRandom::new();
        let priv_k = EphemeralPrivateKey::generate(&agreement::ECDH_P256, &rng).unwrap();
        let pub_k = priv_k.compute_public_key().unwrap();
        let mut auth = [0u8; 16];
        rng.fill(&mut auth).unwrap();
        PushSubscription {
            endpoint: endpoint.into(),
            p256dh: URL_SAFE_NO_PAD.encode(pub_k.as_ref()),
            auth: URL_SAFE_NO_PAD.encode(auth),
        }
    }

    #[test]
    fn ssrf_guard_and_secret_redaction() {
        assert!(validate_push_endpoint("https://fcm.googleapis.com/fcm/send/abc", false).is_ok());
        assert!(validate_push_endpoint("http://fcm.googleapis.com/fcm/send/abc", false).is_err());
        assert!(validate_push_endpoint("https://127.0.0.1/send", false).is_err());
        assert!(validate_push_endpoint("https://169.254.169.254/latest", false).is_err());
        assert!(validate_push_endpoint("https://10.0.0.1/send", false).is_err());
        assert!(validate_push_endpoint("http://127.0.0.1:8080/push", true).is_ok());

        let (pub_k, priv_k) = generate_vapid_keypair().unwrap();
        let cfg = VapidConfig {
            public_key: pub_k,
            private_key: SecretString::new(priv_k.clone()),
            subject: "mailto:ews@example.id".into(),
        };
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains(&priv_k));
        assert!(dbg.contains("[REDACTED]"));
    }

    #[tokio::test]
    async fn delivers_vapid_aes128gcm_and_cleans_up_404_410_only() {
        let seen_auth = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen_clone = Arc::clone(&seen_auth);

        let app = Router::new()
            .route(
                "/ok",
                post(move |headers: HeaderMap| {
                    let seen = Arc::clone(&seen_clone);
                    async move {
                        let a = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        let enc = headers
                            .get("content-encoding")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or("")
                            .to_string();
                        seen.lock().unwrap().push((a, enc));
                        StatusCode::CREATED
                    }
                }),
            )
            .route("/not-found", post(|| async { StatusCode::NOT_FOUND }))
            .route("/gone", post(|| async { StatusCode::GONE }))
            .route("/err", post(|| async { StatusCode::INTERNAL_SERVER_ERROR }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (pub_k, priv_k) = generate_vapid_keypair().unwrap();
        let adapter = WebPushAdapter::new(Some(VapidConfig {
            public_key: pub_k.clone(),
            private_key: SecretString::new(priv_k),
            subject: "mailto:ews@example.id".into(),
        }))
        .with_insecure_loopback_for_tests();

        let store = FakeStore::default();
        let subs = vec![
            make_client_subscription(&format!("http://{addr}/ok")),
            make_client_subscription(&format!("http://{addr}/not-found")),
            make_client_subscription(&format!("http://{addr}/gone")),
            make_client_subscription(&format!("http://{addr}/err")),
        ];

        let report = adapter.send_batch(&subs, br#"{"title":"EWS KRITIS"}"#, &store).await;
        assert_eq!(
            report,
            PushDeliveryReport {
                sent: 1,
                expired_removed: 2,
                failed: 1,
            }
        );

        let seen = seen_auth.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.starts_with("vapid t="));
        assert!(seen[0].0.contains(&format!(", k={pub_k}")));
        assert_eq!(seen[0].1, "aes128gcm");

        let deleted = store.deleted.lock().unwrap();
        assert_eq!(deleted.len(), 2);
        assert!(deleted.contains(&format!("http://{addr}/not-found")));
        assert!(deleted.contains(&format!("http://{addr}/gone")));
        assert!(!deleted.contains(&format!("http://{addr}/err")));
        assert!(!deleted.contains(&format!("http://{addr}/ok")));

        server.abort();
    }
}
