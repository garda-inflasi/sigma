//! Firebase Cloud Messaging, HTTP v1, for Android and iOS.
//!
//! `FCM_SERVICE_ACCOUNT` holds the key of the service account: its JSON on one line, or that JSON in base64. Without it
//! the sender is off. Neither the key, an access token nor the token of a phone is ever logged.

mod jawaban;

use std::fmt;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use chrono::Utc;
use kernel::SecretString;
use notifikasi::application::ports::outbound::{GalatPush, Kiriman, PengirimPush};
use ring::rand::SystemRandom;
use ring::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex;

pub const ENV: &str = "FCM_SERVICE_ACCOUNT";
const FCM: &str = "https://fcm.googleapis.com";
const OAUTH: &str = "https://oauth2.googleapis.com/token";
const CAKUPAN: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// A phone that is off gets the message when it is back within this time.
const UMUR_DETIK: i64 = 86_400;
const UMUR_MENDESAK_DETIK: i64 = 3_600;

#[derive(Deserialize)]
struct KunciAkun {
    project_id: String,
    client_email: String,
    private_key: String,
}

struct Akun {
    proyek: String,
    email: String,
    kunci: RsaKeyPair,
}

struct TokenAkses {
    nilai: SecretString,
    sampai: Instant,
}

pub struct FcmAdapter {
    akun: Option<Akun>,
    client: reqwest::Client,
    fcm: String,
    oauth: String,
    akses: Mutex<Option<TokenAkses>>,
}

impl fmt::Debug for FcmAdapter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let proyek = self.akun.as_ref().map(|a| &a.proyek);
        f.debug_struct("FcmAdapter").field("proyek", &proyek).finish()
    }
}

/// The reasons never quote the key.
fn baca_akun(teks: &str) -> Result<Akun, &'static str> {
    let json = if teks.starts_with('{') {
        teks.as_bytes().to_vec()
    } else {
        STANDARD.decode(teks).map_err(|_| "bukan JSON atau base64")?
    };
    let k: KunciAkun =
        serde_json::from_slice(&json).map_err(|_| "JSON tanpa project_id, client_email, atau private_key")?;
    if k.project_id.is_empty()
        || !k
            .project_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err("project_id tidak valid");
    }
    let isi: String = k
        .private_key
        .lines()
        .filter(|b| !b.starts_with("-----"))
        .map(str::trim)
        .collect();
    let der = STANDARD.decode(isi).map_err(|_| "private_key bukan PEM")?;
    Ok(Akun {
        proyek: k.project_id,
        email: k.client_email,
        kunci: RsaKeyPair::from_pkcs8(&der).map_err(|_| "private_key bukan kunci RSA PKCS#8")?,
    })
}

fn sementara(sebab: impl Into<String>) -> GalatPush {
    GalatPush::Sementara {
        sebab: sebab.into(),
        tunggu: None,
    }
}

fn jaringan(apa: &str, e: &reqwest::Error) -> GalatPush {
    let jenis = if e.is_timeout() {
        "melewati batas waktu"
    } else {
        "tidak terhubung"
    };
    sementara(format!("{apa} {jenis}"))
}

impl FcmAdapter {
    /// Off when the key is missing, and also when it cannot be read; the latter is logged.
    pub fn from_env() -> Self {
        let teks = std::env::var(ENV).unwrap_or_default();
        Self::baru(&teks, FCM, OAUTH)
    }

    /// With other addresses, for tests.
    pub fn baru(akun: &str, fcm: &str, oauth: &str) -> Self {
        let teks = akun.trim();
        let akun = if teks.is_empty() {
            None
        } else {
            baca_akun(teks)
                .inspect_err(|sebab| {
                    tracing::error!(env = ENV, sebab, "kunci FCM tidak bisa dipakai; push mati")
                })
                .ok()
        };
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            akun,
            client,
            fcm: fcm.into(),
            oauth: oauth.into(),
            akses: Mutex::new(None),
        }
    }

    fn pernyataan(&self, akun: &Akun) -> Result<String, GalatPush> {
        let kini = Utc::now().timestamp();
        let klaim = json!({ "iss": akun.email, "scope": CAKUPAN, "aud": self.oauth, "iat": kini, "exp": kini + 3600 });
        let kepala = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let isi = format!("{kepala}.{}", URL_SAFE_NO_PAD.encode(klaim.to_string()));
        let mut ttd = vec![0; akun.kunci.public().modulus_len()];
        akun.kunci
            .sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), isi.as_bytes(), &mut ttd)
            .map_err(|_| GalatPush::Tetap("kunci FCM gagal menandatangani".into()))?;
        Ok(format!("{isi}.{}", URL_SAFE_NO_PAD.encode(ttd)))
    }

    async fn akses(&self, akun: &Akun) -> Result<SecretString, GalatPush> {
        #[derive(Deserialize)]
        struct Jawaban {
            access_token: String,
            expires_in: u64,
        }
        let mut simpanan = self.akses.lock().await;
        if let Some(t) = simpanan.as_ref().filter(|t| t.sampai > Instant::now()) {
            return Ok(t.nilai.clone());
        }
        // Both values are safe in a form as they are: base64url with dots, and a fixed grant type.
        let form = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}",
            self.pernyataan(akun)?
        );
        let resp = self
            .client
            .post(&self.oauth)
            .header("content-type", "application/x-www-form-urlencoded")
            .body(form)
            .send()
            .await
            .map_err(|e| jaringan("token Google", &e))?;
        if !resp.status().is_success() {
            return Err(sementara(format!(
                "token Google ditolak: HTTP {}",
                resp.status().as_u16()
            )));
        }
        let isi = resp.bytes().await.map_err(|e| jaringan("token Google", &e))?;
        let j: Jawaban =
            serde_json::from_slice(&isi).map_err(|_| sementara("jawaban token Google tidak dikenal"))?;
        let nilai = SecretString::new(j.access_token);
        *simpanan = Some(TokenAkses {
            nilai: nilai.clone(),
            sampai: Instant::now() + Duration::from_secs(j.expires_in.saturating_sub(60)),
        });
        Ok(nilai)
    }
}

fn pesan(k: &Kiriman<'_>) -> Value {
    let umur = if k.jenis.is_mendesak() {
        UMUR_MENDESAK_DETIK
    } else {
        UMUR_DETIK
    };
    // A second copy of the same notification replaces the first one on the screen.
    let kunci = k.kunci.to_string();
    json!({ "message": {
        "token": k.token.buka(),
        "notification": { "title": k.isi.judul, "body": k.isi.teks },
        "data": { "type": k.jenis.nama(), "id": k.id, "kunci": kunci },
        "android": { "priority": "HIGH", "ttl": format!("{umur}s"), "notification": { "tag": kunci } },
        "apns": {
            "headers": {
                "apns-priority": "10",
                "apns-collapse-id": kunci,
                "apns-expiration": (Utc::now().timestamp() + umur).to_string(),
            },
            "payload": { "aps": { "sound": "default" } },
        },
    } })
}

#[async_trait]
impl PengirimPush for FcmAdapter {
    fn is_aktif(&self) -> bool {
        self.akun.is_some()
    }

    async fn kirim(&self, k: &Kiriman<'_>) -> Result<(), GalatPush> {
        let Some(akun) = &self.akun else {
            return Err(GalatPush::Tetap("FCM belum dikonfigurasi".into()));
        };
        let akses = self.akses(akun).await?;
        let resp = self
            .client
            .post(format!("{}/v1/projects/{}/messages:send", self.fcm, akun.proyek))
            .bearer_auth(akses.expose())
            .header("content-type", "application/json")
            .body(pesan(k).to_string())
            .send()
            .await
            .map_err(|e| jaringan("FCM", &e))?;
        let status = resp.status().as_u16();
        if resp.status().is_success() {
            return Ok(());
        }
        if status == 401 {
            *self.akses.lock().await = None;
        }
        let tunggu = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .map(Duration::from_secs);
        let isi = resp.bytes().await.unwrap_or_default();
        Err(jawaban::galat(status, tunggu, &isi))
    }
}
