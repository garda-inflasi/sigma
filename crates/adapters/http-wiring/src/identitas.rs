//! Ports of the `identity` context that are not PostgreSQL.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use email_adapter::EmailAdapter;
use geoip::GeoIpAdapter;
use http_api::G1LiveDeps;
use identity::application::ports::inbound::{AwalGoogle, RahasiaMfa, SesiPemanggil};
use identity::application::ports::outbound::{
    Google, Impersonasi, KredensialPasskey, Kriptografi, Lokasi, PenandaCabut, PenggunaGoogle, Sandi, Surat,
    TantanganGoogle, VerifikatorPasskey,
};
use identity::application::{GalatGoogle, GalatPasskey, IdentitasDeps, IdentitasUseCases};
use identity::domain::akun::{Akun, ImpersonasiBerjalan, Metode};
use identity::domain::sesi::{Asal, UMUR_AKSES_DETIK};
use kernel::{KernelError, RepoError, SecretString, SystemClock, TokenClaims};
use passkey_adapter::{PasskeyAdapter, PasskeyError};
use pg_app::repos::identitas::PgIdentitas;
use postgres_primary::PgAuthOps;
use postgres_primary::impersonasi_ops::Pemanggil;
use rand::{Rng, RngCore};
use redis_adapter::RedisAdapter;
use security::jwt::{DEFAULT_ISSUER, JwtManager};
use security::keyring::Keyring;
use security::qr::{build_otpauth_uri, encode_base32_nopad};
use security::totp::{decode_stored_secret, encode_secret_b64, verify_totp};
use security::{password, sha256_hex};
use serde_json::Value;
use sso_oidc::{SsoOidcAdapter, VerifiedGoogleUser, generate_pkce_pair};
use uuid::Uuid;

/// Seconds the end of an impersonation is remembered; longer than its access token lives after the database was asked.
const INGAT_IMPERSONASI_DETIK: u64 = 300;

const PENERBIT_TOTP: &str = "GardaInflasi";
/// Without characters that are easily confused (0/O, 1/I/L).
const ALFABET_CADANGAN: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";

fn internal(e: impl std::fmt::Display) -> RepoError {
    RepoError::Internal(e.to_string())
}

struct SandiBcrypt;

async fn di_utas_lain<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, RepoError> {
    tokio::task::spawn_blocking(f).await.map_err(internal)
}

#[async_trait]
impl Sandi for SandiBcrypt {
    async fn is_cocok(&self, sandi: &SecretString, tersimpan: Option<&SecretString>) -> Result<bool, RepoError> {
        let (sandi, tersimpan) = (sandi.clone(), tersimpan.cloned());
        di_utas_lain(move || match tersimpan {
            Some(hash) => password::verify_password(sandi.expose(), hash.expose()),
            None => {
                password::dummy_verify(sandi.expose());
                false
            }
        })
        .await
    }

    async fn hash(&self, sandi: &SecretString) -> Result<SecretString, RepoError> {
        let sandi = sandi.clone();
        di_utas_lain(move || password::hash_password(sandi.expose()))
            .await?
            .map(SecretString::new)
            .map_err(internal)
    }
}

struct Kripto {
    jwt: Arc<JwtManager>,
    keyring: Option<Arc<Keyring>>,
}

impl Kripto {
    fn keyring(&self) -> Result<&Keyring, RepoError> {
        self.keyring.as_deref().ok_or_else(|| RepoError::Unavailable("kunci MFA belum dipasang".into()))
    }
}

impl Kriptografi for Kripto {
    fn totp_baru(&self, email: &str) -> Result<(SecretString, RahasiaMfa), RepoError> {
        let mut rahasia = [0u8; 20];
        rand::rng().fill_bytes(&mut rahasia);
        let segel = self.keyring()?.seal(&encode_secret_b64(&rahasia)).map_err(internal)?;
        let untuk_aplikasi = RahasiaMfa {
            base32: SecretString::new(encode_base32_nopad(&rahasia)),
            uri: SecretString::new(build_otpauth_uri(PENERBIT_TOTP, email, &rahasia)),
        };
        Ok((SecretString::new(segel), untuk_aplikasi))
    }

    fn kode_cadangan(&self) -> SecretString {
        let mut rng = rand::rng();
        let mut huruf = || char::from(ALFABET_CADANGAN[rng.random_range(0..ALFABET_CADANGAN.len())]);
        let mut kelompok = || (0..5).map(|_| huruf()).collect::<String>();
        SecretString::new(format!("{}-{}", kelompok(), kelompok()))
    }

    fn hash(&self, teks: &str) -> String {
        sha256_hex(teks.as_bytes())
    }

    fn token_acak(&self) -> SecretString {
        SecretString::new(http_api::auth::new_opaque_token())
    }

    fn pengganti(&self, lama: &SecretString) -> SecretString {
        SecretString::new(self.jwt.refresh_successor(lama.expose()))
    }

    fn tanda_tangani(&self, klaim: &TokenClaims) -> Result<SecretString, RepoError> {
        let klaim = TokenClaims {
            iss: DEFAULT_ISSUER.into(),
            jti: Some(Uuid::new_v4().to_string()),
            ..klaim.clone()
        };
        self.jwt.sign_access(&klaim).map(SecretString::new).map_err(internal)
    }

    fn baca_akses(&self, token: &SecretString) -> Option<SesiPemanggil> {
        let klaim = self.jwt.verify(token.expose()).ok()?;
        let impersonasi_id = match &klaim.imp {
            Some(imp) => Some(Uuid::parse_str(&imp.id).ok()?),
            None => None,
        };
        Some(SesiPemanggil {
            pengguna_id: Uuid::parse_str(&klaim.user_id).ok()?,
            sesi_id: klaim.sid.as_deref().and_then(|s| Uuid::parse_str(s).ok()),
            impersonasi_id,
        })
    }

    fn tantangan(&self, akun: &Akun, metode: Metode) -> Result<SecretString, RepoError> {
        self.jwt
            .issue_mfa_challenge_token(akun.id.to_string(), &akun.peran, metode.nama())
            .map(SecretString::new)
            .map_err(internal)
    }

    fn baca_tantangan(&self, token: &SecretString) -> Option<(Uuid, Metode)> {
        let klaim = self.jwt.verify_mfa_challenge(token.expose()).ok()?;
        let id = Uuid::parse_str(&klaim.user_id).ok()?;
        Some((id, Metode::dari_nama(klaim.metode_login.as_deref().unwrap_or_default())))
    }

    fn langkah_totp(
        &self,
        rahasia: &SecretString,
        kode: &str,
        langkah_terakhir: i64,
        sekarang: DateTime<Utc>,
    ) -> Result<Option<i64>, RepoError> {
        let polos = self.keyring()?.open(rahasia.expose()).map_err(internal)?;
        let rahasia = decode_stored_secret(&polos).ok_or_else(|| internal("format rahasia MFA tidak dikenal"))?;
        Ok(verify_totp(&rahasia, kode, sekarang.timestamp(), langkah_terakhir))
    }
}

struct SuratEmail(Option<Arc<EmailAdapter>>);

#[async_trait]
impl Surat for SuratEmail {
    async fn reset_sandi(&self, email: &str, nama: &str, token: &SecretString) -> Result<(), RepoError> {
        let Some(adapter) = &self.0 else {
            return Err(RepoError::Unavailable("pengiriman email belum dipasang".into()));
        };
        adapter.send_password_reset(email, nama, token.expose()).await.map_err(internal)
    }
}

struct PenandaRedis(Option<Arc<RedisAdapter>>);

#[async_trait]
impl PenandaCabut for PenandaRedis {
    async fn tandai(&self, sesi: &[Uuid]) {
        if let Some(redis) = &self.0 {
            for id in sesi {
                redis.mark_session_revoked(&id.to_string(), UMUR_AKSES_DETIK as u64).await;
            }
        }
    }
}

struct GoogleOidc(Option<Arc<SsoOidcAdapter>>);

impl GoogleOidc {
    fn sso(&self) -> Result<&SsoOidcAdapter, GalatGoogle> {
        self.0.as_deref().filter(|s| s.is_enabled()).ok_or(GalatGoogle::Nonaktif)
    }
}

fn galat_google(e: KernelError) -> GalatGoogle {
    match e {
        KernelError::Internal(e) => GalatGoogle::Repo(RepoError::Unavailable(e)),
        KernelError::Conflict(_) => GalatGoogle::Nonaktif,
        e => GalatGoogle::Ditolak(e.to_string()),
    }
}

fn pengguna_google(u: VerifiedGoogleUser) -> PenggunaGoogle {
    PenggunaGoogle { subject: u.subject, email: u.email }
}

#[async_trait]
impl Google for GoogleOidc {
    fn is_aktif(&self) -> bool {
        self.sso().is_ok()
    }

    fn mulai(&self) -> Result<(AwalGoogle, SecretString), GalatGoogle> {
        let sso = self.sso()?;
        let pkce = generate_pkce_pair();
        let url = sso.build_authorize_url(&pkce).map_err(galat_google)?;
        let awal = AwalGoogle { state: pkce.state, nonce: pkce.nonce, url };
        Ok((awal, SecretString::new(pkce.code_verifier)))
    }

    async fn dari_kode(&self, kode: &SecretString, t: &TantanganGoogle) -> Result<PenggunaGoogle, GalatGoogle> {
        let hasil = self.sso()?.exchange_code(kode.expose().trim(), t.verifier.expose(), &t.nonce).await;
        hasil.map(pengguna_google).map_err(galat_google)
    }

    async fn dari_id_token(&self, token: &SecretString, nonce: &str) -> Result<PenggunaGoogle, GalatGoogle> {
        let hasil = self.sso()?.user_from_id_token(token.expose().trim(), nonce).await;
        hasil.map(pengguna_google).map_err(galat_google)
    }
}

struct PasskeyWeb(Option<Arc<PasskeyAdapter>>);

impl PasskeyWeb {
    fn rp(&self) -> Result<&PasskeyAdapter, GalatPasskey> {
        self.0.as_deref().ok_or(GalatPasskey::Nonaktif)
    }
}

fn galat_passkey(e: PasskeyError) -> GalatPasskey {
    match e {
        PasskeyError::Rejected(alasan) => GalatPasskey::Ditolak(alasan),
        PasskeyError::Internal(e) => GalatPasskey::Repo(RepoError::Internal(e)),
    }
}

impl VerifikatorPasskey for PasskeyWeb {
    fn is_aktif(&self) -> bool {
        self.0.is_some()
    }

    fn mulai_daftar(&self, akun: &Akun, terdaftar: &[Value]) -> Result<(Value, String), GalatPasskey> {
        self.rp()?.start_registration(akun.id, &akun.email, &akun.nama, terdaftar).map_err(galat_passkey)
    }

    fn selesai_daftar(&self, keadaan: &str, jawaban: &Value) -> Result<KredensialPasskey, GalatPasskey> {
        let k = self.rp()?.finish_registration(keadaan, jawaban).map_err(galat_passkey)?;
        Ok(KredensialPasskey { id: k.credential_id, kunci: k.key })
    }

    fn mulai_masuk(&self) -> Result<(Value, String), GalatPasskey> {
        self.rp()?.start_login().map_err(galat_passkey)
    }

    fn pemilik(&self, jawaban: &Value) -> Option<(Uuid, String)> {
        self.rp().ok()?.identify(jawaban)
    }

    fn selesai_masuk(&self, keadaan: &str, jawaban: &Value, kunci: &Value) -> Result<Value, GalatPasskey> {
        self.rp()?.finish_login(keadaan, jawaban, kunci).map_err(galat_passkey)
    }
}

struct LokasiGeoIp(Option<Arc<GeoIpAdapter>>);

impl Lokasi for LokasiGeoIp {
    fn kota(&self, ip: &str) -> Option<String> {
        self.0.as_ref()?.lookup_str(ip)?.city
    }
}

struct ImpersonasiPg {
    ops: Arc<PgAuthOps>,
    redis: Option<Arc<RedisAdapter>>,
}

#[async_trait]
impl Impersonasi for ImpersonasiPg {
    async fn berjalan(&self, s: SesiPemanggil) -> Result<Option<ImpersonasiBerjalan>, RepoError> {
        let pemanggil = Pemanggil { user_id: s.pengguna_id, sid: s.sesi_id, impersonasi: s.impersonasi_id };
        let rec = self.ops.check_impersonation(pemanggil).await.map_err(internal)?;
        Ok(rec.map(|r| ImpersonasiBerjalan {
            id: r.id,
            pelaku_id: r.pelaku_id,
            pelaku_nama: r.pelaku_nama,
            pelaku_email: r.pelaku_email,
            pelaku_peran: r.pelaku_peran,
            mulai: r.mulai,
            sampai: r.kedaluwarsa,
        }))
    }

    async fn akhiri(&self, id: Uuid, asal: &Asal) -> Result<Option<Uuid>, RepoError> {
        let sesi = self.ops.end_impersonation(id, "LOGOUT", None, asal).await.map_err(internal)?;
        if let Some(redis) = &self.redis {
            redis.set_impersonation_status(&id.to_string(), false, INGAT_IMPERSONASI_DETIK).await;
        }
        Ok(sesi)
    }
}

/// `None` without a database or a key to sign tokens with.
pub(crate) fn identitas(deps: &G1LiveDeps) -> Option<IdentitasUseCases> {
    let (ops, jwt) = (deps.auth_ops.clone()?, deps.jwt.clone()?);
    let pg = Arc::new(PgIdentitas::new(ops.pool().clone()));
    Some(identity::application::build(IdentitasDeps {
        queries: pg.clone(),
        uow: pg.clone(),
        percobaan: pg.clone(),
        state_google: pg.clone(),
        tantangan_passkey: pg,
        passkey: Arc::new(PasskeyWeb(deps.passkey.clone())),
        sandi: Arc::new(SandiBcrypt),
        kripto: Arc::new(Kripto { jwt, keyring: deps.keyring.clone() }),
        surat: Arc::new(SuratEmail(deps.email.clone())),
        penanda: Arc::new(PenandaRedis(deps.redis.clone())),
        google: Arc::new(GoogleOidc(deps.sso.clone())),
        lokasi: Arc::new(LokasiGeoIp(deps.geoip.clone())),
        impersonasi: Arc::new(ImpersonasiPg { ops, redis: deps.redis.clone() }),
        clock: Arc::new(SystemClock),
    }))
}
