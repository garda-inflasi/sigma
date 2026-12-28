//! What this context needs from the outside.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use kernel::{RepoError, SecretString, TokenClaims};
use serde_json::Value;
use uuid::Uuid;

use super::inbound::{AwalGoogle, RahasiaMfa, SesiPemanggil};
use crate::application::{GalatGoogle, GalatPasskey, Tautan};
use crate::domain::aktivitas::{Aktivitas, Kejadian, PerangkatSesi, SesiAktif};
use crate::domain::akun::{Akun, ImpersonasiBerjalan, Metode};
use crate::domain::passkey::Passkey;
use crate::domain::profil::Profil;
use crate::domain::sesi::{Asal, KeadaanSesi, Klien, Perangkat, SesiImpersonasi, TokenTersimpan};

#[async_trait]
pub trait IdentitasQueries: Send + Sync {
    /// Whatever its status; `email` as `email_baku` writes it.
    async fn akun_by_email(&self, email: &str) -> Result<Option<Akun>, RepoError>;
    async fn akun(&self, id: Uuid) -> Result<Option<Akun>, RepoError>;
    /// Live sessions, most recently used first. Impersonations are left out.
    async fn sesi_aktif(&self, pengguna_id: Uuid) -> Result<Vec<SesiAktif>, RepoError>;
    /// Sign-in events, newest first, after the given one.
    async fn kejadian_masuk(
        &self,
        pengguna_id: Uuid,
        setelah: Option<(DateTime<Utc>, String)>,
        limit: i64,
    ) -> Result<Vec<Kejadian>, RepoError>;
    /// Audited actions by the account or by others on it, newest first, after the given one.
    async fn aktivitas(
        &self,
        pengguna_id: Uuid,
        setelah: Option<(DateTime<Utc>, i64)>,
        limit: i64,
    ) -> Result<Vec<Aktivitas>, RepoError>;
    async fn profil(&self, id: Uuid) -> Result<Option<Profil>, RepoError>;
    /// Permissions of the role and those given to the account, as every request is checked against.
    async fn izin(&self, akun: &Akun) -> Result<Vec<String>, RepoError>;
    /// Oldest first.
    async fn passkey(&self, pengguna_id: Uuid) -> Result<Vec<Passkey>, RepoError>;
    /// Public keys of the account.
    async fn kunci_passkey(&self, pengguna_id: Uuid) -> Result<Vec<Value>, RepoError>;
    /// Id the account had before ids became UUIDs.
    async fn id_lama(&self, id: Uuid) -> Result<Option<String>, RepoError>;
}

/// What the owner of an account may change about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kontak {
    pub nama: String,
    pub telepon: Option<String>,
}

/// The session a credential change was made from; empty without one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SesiIni {
    pub mulai: Option<DateTime<Utc>>,
    pub perangkat: Perangkat,
    pub kota: Option<String>,
}

/// Row of a new refresh token; only the hash is stored.
#[derive(Debug, Clone)]
pub struct TokenBaru<'a> {
    pub pengguna_id: Uuid,
    pub sesi_id: Uuid,
    pub hash: &'a str,
    pub sesi_mulai: DateTime<Utc>,
    pub dibuat: DateTime<Utc>,
    pub kedaluwarsa: DateTime<Utc>,
    pub impersonasi: Option<SesiImpersonasi>,
    pub asal: &'a Asal,
    pub perangkat: &'a Perangkat,
    pub kota: Option<&'a str>,
}

/// Row of the audit log. The account itself is the actor.
#[derive(Debug, Clone)]
pub struct Jejak<'a> {
    pub pengguna_id: Uuid,
    pub aksi: &'static str,
    pub entitas: (&'static str, String),
    pub hasil: &'static str,
    pub sebelum: Option<Value>,
    pub sesudah: Option<Value>,
    pub metadata: Option<Value>,
    pub asal: &'a Asal,
}

impl<'a> Jejak<'a> {
    /// Something that succeeded on the account.
    pub fn akun(pengguna_id: Uuid, aksi: &'static str, asal: &'a Asal) -> Self {
        Self {
            pengguna_id,
            aksi,
            entitas: ("pengguna", pengguna_id.to_string()),
            hasil: "BERHASIL",
            sebelum: None,
            sesudah: None,
            metadata: None,
            asal,
        }
    }
}

#[async_trait]
pub trait IdentitasUow: Send + Sync {
    async fn mulai(&self) -> Result<Box<dyn IdentitasTx>, RepoError>;
}

/// One unit of work; dropping it without [`IdentitasTx::commit`] undoes everything. The audit row comes last, because
/// it holds the whole audit chain.
#[async_trait]
pub trait IdentitasTx: Send {
    /// The account as this transaction sees it.
    async fn akun(&mut self, id: Uuid) -> Result<Option<Akun>, RepoError>;
    async fn izin(&mut self, akun: &Akun) -> Result<Vec<String>, RepoError>;

    async fn simpan_token(&mut self, token: &TokenBaru<'_>) -> Result<(), RepoError>;
    /// Find a refresh token of `klien` and hold its row, so that simultaneous refreshes take turns.
    async fn kunci_token(&mut self, hash: &str, klien: Klien) -> Result<Option<TokenTersimpan>, RepoError>;
    async fn keadaan_sesi(&mut self, sesi_id: Uuid, hash_pengganti: &str) -> Result<KeadaanSesi, RepoError>;
    async fn tandai_diputar(&mut self, token_id: i64, pada: DateTime<Utc>) -> Result<(), RepoError>;
    /// Device of the ended session; `None` when the account has no such live session.
    async fn cabut_sesi(
        &mut self,
        pengguna_id: Uuid,
        sesi_id: Uuid,
    ) -> Result<Option<PerangkatSesi>, RepoError>;
    /// Ids of the ended sessions.
    async fn cabut_semua(&mut self, pengguna_id: Uuid, kecuali: Option<Uuid>)
    -> Result<Vec<Uuid>, RepoError>;
    /// The live session of the account, held until the end. An impersonation is not one.
    async fn sesi_ini(&mut self, pengguna_id: Uuid, sesi_id: Uuid) -> Result<Option<SesiIni>, RepoError>;
    /// Mark the live tokens of a session as exchanged.
    async fn pensiunkan_token(&mut self, sesi_id: Uuid, pada: DateTime<Utc>) -> Result<(), RepoError>;
    async fn catat_masuk(&mut self, pengguna_id: Uuid, pada: DateTime<Utc>) -> Result<(), RepoError>;

    async fn simpan_token_reset(
        &mut self,
        pengguna_id: Uuid,
        hash: &str,
        kedaluwarsa: DateTime<Utc>,
    ) -> Result<(), RepoError>;
    /// Use up the token of a link. `None` when it is unknown, used, withdrawn or too old.
    async fn pakai_tautan(
        &mut self,
        tautan: Tautan,
        hash: &str,
        pada: DateTime<Utc>,
    ) -> Result<Option<Uuid>, RepoError>;
    /// Also clears the duty to change it.
    async fn ganti_sandi(&mut self, pengguna_id: Uuid, hash: &SecretString) -> Result<(), RepoError>;
    async fn aktifkan(&mut self, pengguna_id: Uuid) -> Result<(), RepoError>;

    /// `false` when a code of this or a later step was accepted before.
    async fn majukan_totp(&mut self, pengguna_id: Uuid, langkah: i64) -> Result<bool, RepoError>;
    /// Use up one unused backup code stored under one of `hash`.
    async fn pakai_kode_cadangan(&mut self, pengguna_id: Uuid, hash: &[String]) -> Result<bool, RepoError>;
    /// Replace all backup codes of the account.
    async fn ganti_kode_cadangan(&mut self, pengguna_id: Uuid, hash: &[String]) -> Result<(), RepoError>;
    /// Store a secret that is not in use yet; `false` when the second step is already on.
    async fn simpan_rahasia_totp(
        &mut self,
        pengguna_id: Uuid,
        segel: &SecretString,
    ) -> Result<bool, RepoError>;
    /// Switching it off also forgets the secret.
    async fn ubah_mfa(&mut self, pengguna_id: Uuid, is_aktif: bool) -> Result<(), RepoError>;

    /// `None` when the device is enrolled already.
    async fn simpan_passkey(
        &mut self,
        pengguna_id: Uuid,
        kredensial: &KredensialPasskey,
        nama: &str,
    ) -> Result<Option<Passkey>, RepoError>;
    async fn jumlah_passkey(&mut self, pengguna_id: Uuid) -> Result<usize, RepoError>;
    /// Find an enrolled device by its credential and hold it, so that a counter is checked once.
    async fn kunci_kredensial(&mut self, kredensial_id: &str) -> Result<Option<PasskeyTersimpan>, RepoError>;
    async fn catat_pakai_passkey(
        &mut self,
        id: Uuid,
        kunci: &Value,
        pada: DateTime<Utc>,
    ) -> Result<(), RepoError>;
    /// Name of the removed one; `None` when the account has no such passkey.
    async fn hapus_passkey(&mut self, pengguna_id: Uuid, id: Uuid) -> Result<Option<String>, RepoError>;
    async fn hapus_semua_passkey(&mut self, pengguna_id: Uuid) -> Result<u64, RepoError>;

    /// Read and hold the account.
    async fn kunci_kontak(&mut self, pengguna_id: Uuid) -> Result<Option<Kontak>, RepoError>;
    async fn ubah_kontak(&mut self, pengguna_id: Uuid, kontak: &Kontak) -> Result<(), RepoError>;
    async fn tautkan_google(&mut self, pengguna_id: Uuid, subject: &str) -> Result<(), RepoError>;

    async fn audit(&mut self, jejak: Jejak<'_>) -> Result<(), RepoError>;
    async fn commit(self: Box<Self>) -> Result<(), RepoError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Percobaan {
    Boleh,
    TerkunciSampai(DateTime<Utc>),
}

/// Attempts per account. Every call stands on its own, so a failed attempt counts although nothing else is stored.
#[async_trait]
pub trait PencatatPercobaan: Send + Sync {
    /// Count one attempt before judging it, so that simultaneous guesses cannot slip past the limit.
    async fn mulai(&self, kunci: &str) -> Result<Percobaan, RepoError>;
    /// Keep a refused attempt for the sign-in history of the account. Takes as long without an account.
    async fn catat_gagal(
        &self,
        pengguna_id: Option<Uuid>,
        ip: Option<&str>,
        alasan: &'static str,
    ) -> Result<(), RepoError>;
    /// It was right: forget the earlier ones.
    async fn berhasil(&self, kunci: &str) -> Result<(), RepoError>;
}

/// Nonces of Google sign-ins that have started.
#[async_trait]
pub trait StateGoogle: Send + Sync {
    async fn simpan(&self, hash: &str, tantangan: &TantanganGoogle) -> Result<(), RepoError>;
    /// Use it up.
    async fn pakai(&self, hash: &str) -> Result<Option<TantanganGoogle>, RepoError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TantanganGoogle {
    pub nonce: String,
    pub verifier: SecretString,
}

/// Ceremonies that have started. One of an account can only be finished by that account.
#[async_trait]
pub trait TantanganPasskey: Send + Sync {
    async fn simpan(&self, hash: &str, pengguna_id: Option<Uuid>, keadaan: &str) -> Result<(), RepoError>;
    /// Use it up.
    async fn pakai(&self, hash: &str, pengguna_id: Option<Uuid>) -> Result<Option<String>, RepoError>;
}

/// Public key a device made for an account.
#[derive(Debug, Clone, PartialEq)]
pub struct KredensialPasskey {
    pub id: String,
    pub kunci: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PasskeyTersimpan {
    pub id: Uuid,
    pub pengguna_id: Uuid,
    pub kunci: Value,
}

/// WebAuthn. The strings are state to keep on the server between the two halves of a ceremony.
pub trait VerifikatorPasskey: Send + Sync {
    fn is_aktif(&self) -> bool;
    fn mulai_daftar(&self, akun: &Akun, terdaftar: &[Value]) -> Result<(Value, String), GalatPasskey>;
    fn selesai_daftar(&self, keadaan: &str, jawaban: &Value) -> Result<KredensialPasskey, GalatPasskey>;
    fn mulai_masuk(&self) -> Result<(Value, String), GalatPasskey>;
    /// Account and credential an answer claims to be of. Nothing is proven yet.
    fn pemilik(&self, jawaban: &Value) -> Option<(Uuid, String)>;
    /// The stored key with its new counter.
    fn selesai_masuk(&self, keadaan: &str, jawaban: &Value, kunci: &Value) -> Result<Value, GalatPasskey>;
}

/// Passwords. Hashing is slow on purpose, so it must not block the caller's thread.
#[async_trait]
pub trait Sandi: Send + Sync {
    /// Takes as long without a stored password as with one, and is then `false`.
    async fn is_cocok(
        &self,
        sandi: &SecretString,
        tersimpan: Option<&SecretString>,
    ) -> Result<bool, RepoError>;
    async fn hash(&self, sandi: &SecretString) -> Result<SecretString, RepoError>;
}

pub trait Kriptografi: Send + Sync {
    fn hash(&self, teks: &str) -> String;
    fn token_acak(&self) -> SecretString;
    /// The one token that may replace `lama`. Being derived, it can be sent again when the answer was lost.
    fn pengganti(&self, lama: &SecretString) -> SecretString;
    fn tanda_tangani(&self, klaim: &TokenClaims) -> Result<SecretString, RepoError>;
    /// Session of an access token that is still valid.
    fn baca_akses(&self, token: &SecretString) -> Option<SesiPemanggil>;
    fn tantangan(&self, akun: &Akun, metode: Metode) -> Result<SecretString, RepoError>;
    fn baca_tantangan(&self, token: &SecretString) -> Option<(Uuid, Metode)>;
    /// A new secret: sealed for storage, and as the authenticator app of `email` needs it.
    fn totp_baru(&self, email: &str) -> Result<(SecretString, RahasiaMfa), RepoError>;
    /// A random backup code, as shown to the user.
    fn kode_cadangan(&self) -> SecretString;
    /// Time step of the code, or `None` when it is wrong or not newer than `langkah_terakhir`.
    fn langkah_totp(
        &self,
        rahasia: &SecretString,
        kode: &str,
        langkah_terakhir: i64,
        sekarang: DateTime<Utc>,
    ) -> Result<Option<i64>, RepoError>;
}

#[async_trait]
pub trait Surat: Send + Sync {
    async fn reset_sandi(&self, email: &str, nama: &str, token: &SecretString) -> Result<(), RepoError>;
}

/// Tells every API at once that a session ended. Best effort: without it the database is asked.
#[async_trait]
pub trait PenandaCabut: Send + Sync {
    async fn tandai(&self, sesi: &[Uuid]);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PenggunaGoogle {
    pub subject: String,
    /// Verified by Google.
    pub email: String,
}

#[async_trait]
pub trait Google: Send + Sync {
    fn is_aktif(&self) -> bool;
    fn mulai(&self) -> Result<(AwalGoogle, SecretString), GalatGoogle>;
    async fn dari_kode(
        &self,
        kode: &SecretString,
        tantangan: &TantanganGoogle,
    ) -> Result<PenggunaGoogle, GalatGoogle>;
    async fn dari_id_token(&self, token: &SecretString, nonce: &str) -> Result<PenggunaGoogle, GalatGoogle>;
}

pub trait Lokasi: Send + Sync {
    /// City of an address, when it is known.
    fn kota(&self, ip: &str) -> Option<String>;
}

/// Acting as another account; its rules live elsewhere.
#[async_trait]
pub trait Impersonasi: Send + Sync {
    /// `None` when it may not go on.
    async fn berjalan(&self, sesi: SesiPemanggil) -> Result<Option<ImpersonasiBerjalan>, RepoError>;
    /// End it because of a sign-out; returns its session.
    async fn akhiri(&self, impersonasi_id: Uuid, asal: &Asal) -> Result<Option<Uuid>, RepoError>;
}
