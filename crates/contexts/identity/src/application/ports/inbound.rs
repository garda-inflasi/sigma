//! What an API can ask of this context.

use async_trait::async_trait;
use kernel::SecretString;
use serde_json::Value;
use uuid::Uuid;

use crate::application::IdentitasError;
use crate::domain::aktivitas::{Aktivitas, Kejadian, SesiAktif};
use crate::domain::akun::Akun;
use crate::domain::passkey::Passkey;
use crate::domain::profil::Profil;
use crate::domain::sesi::Asal;

/// Tokens of a session that just started or was just renewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SesiTerbit {
    pub akses: SecretString,
    pub refresh: SecretString,
    /// Seconds the access token lives.
    pub berlaku_detik: i64,
    pub akun: Akun,
    pub izin: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HasilMasuk {
    Sesi(Box<SesiTerbit>),
    /// The account has a second step; nothing but this token is handed out before it is passed.
    PerluMfa {
        tantangan: SecretString,
        berlaku_detik: i64,
    },
}

#[derive(Debug, Clone)]
pub struct MasukCommand {
    pub email: String,
    pub sandi: SecretString,
    pub asal: Asal,
}

#[async_trait]
pub trait Masuk: Send + Sync {
    async fn jalankan(&self, cmd: MasukCommand) -> Result<HasilMasuk, IdentitasError>;
}

#[derive(Debug, Clone)]
pub enum KodeMfa {
    Totp(SecretString),
    Cadangan(SecretString),
    /// Either of the two, for a form with one field.
    Apa(SecretString),
}

#[derive(Debug, Clone)]
pub struct ValidasiMfaCommand {
    pub tantangan: SecretString,
    pub kode: KodeMfa,
    pub asal: Asal,
}

#[async_trait]
pub trait ValidasiMfa: Send + Sync {
    async fn jalankan(&self, cmd: ValidasiMfaCommand) -> Result<SesiTerbit, IdentitasError>;
}

/// Start of a Google sign-in. `state` and `nonce` work once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwalGoogle {
    pub state: String,
    pub nonce: String,
    /// Page of Google to send a browser to.
    pub url: String,
}

#[derive(Debug, Clone)]
pub enum BuktiGoogle {
    /// Code of the browser flow.
    Kode(SecretString),
    /// ID token of the sign-in on a phone.
    IdToken(SecretString),
}

#[derive(Debug, Clone)]
pub struct MasukGoogleCommand {
    pub state: String,
    pub bukti: BuktiGoogle,
    pub asal: Asal,
}

/// Google signs in an account that exists; it never creates one.
#[async_trait]
pub trait MasukGoogle: Send + Sync {
    fn is_aktif(&self) -> bool;
    async fn mulai(&self) -> Result<AwalGoogle, IdentitasError>;
    async fn jalankan(&self, cmd: MasukGoogleCommand) -> Result<HasilMasuk, IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct AktivasiCommand {
    pub kode_undangan: SecretString,
    pub sandi: SecretString,
    pub asal: Asal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetelahAktivasi {
    /// Sign in at once.
    Masuk,
    /// Send the person to the sign-in page, as the web does.
    Berhenti,
}

/// First password of an invited account.
#[async_trait]
pub trait Aktivasi: Send + Sync {
    /// `None` only for [`SetelahAktivasi::Berhenti`].
    async fn jalankan(
        &self,
        cmd: AktivasiCommand,
        setelah: SetelahAktivasi,
    ) -> Result<Option<HasilMasuk>, IdentitasError>;
}

/// Send a link to set a new password. Never tells whether the address is known; run it after the answer was sent, or
/// the time it takes tells.
#[async_trait]
pub trait MintaReset: Send + Sync {
    async fn jalankan(&self, email: &str);
}

#[derive(Debug, Clone)]
pub struct ResetSandiCommand {
    pub token: SecretString,
    pub sandi: SecretString,
    pub asal: Asal,
}

/// Set a new password with the link; every session of the account ends.
#[async_trait]
pub trait ResetSandi: Send + Sync {
    async fn jalankan(&self, cmd: ResetSandiCommand) -> Result<(), IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct PerbaruiSesiCommand {
    pub refresh: SecretString,
    pub asal: Asal,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SesiDiperbarui {
    pub akses: SecretString,
    /// `None` when another request made at the same moment already got the only replacement.
    pub refresh: Option<SecretString>,
    pub berlaku_detik: i64,
    pub wajib_ganti_password: bool,
    pub wajib_setup_mfa: bool,
}

#[async_trait]
pub trait PerbaruiSesi: Send + Sync {
    async fn jalankan(&self, cmd: PerbaruiSesiCommand) -> Result<SesiDiperbarui, IdentitasError>;
}

/// Session of a request, as its access token names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SesiPemanggil {
    pub pengguna_id: Uuid,
    pub sesi_id: Option<Uuid>,
    pub impersonasi_id: Option<Uuid>,
}

#[derive(Debug, Clone)]
pub enum BuktiKeluar {
    Pemanggil(SesiPemanggil),
    /// Either token of the session, whichever is still known. Unknown ones are not an error: leaving always works.
    Token {
        akses: Option<SecretString>,
        refresh: Option<SecretString>,
    },
}

#[async_trait]
pub trait Keluar: Send + Sync {
    async fn jalankan(&self, bukti: BuktiKeluar, asal: Asal) -> Result<(), IdentitasError>;
}

/// End every session of the account and tell how many there were.
#[async_trait]
pub trait KeluarSemua: Send + Sync {
    async fn jalankan(&self, pengguna_id: Uuid, asal: Asal) -> Result<usize, IdentitasError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilLengkap {
    pub profil: Profil,
    /// As every request of the account is checked against, read now.
    pub izin: Vec<String>,
}

#[async_trait]
pub trait ProfilSaya: Send + Sync {
    async fn jalankan(&self, pengguna_id: Uuid) -> Result<ProfilLengkap, IdentitasError>;
}

/// `None` leaves a field as it is; an empty phone number removes it.
#[derive(Debug, Clone)]
pub struct UbahProfilCommand {
    pub pengguna_id: Uuid,
    pub nama: Option<String>,
    pub telepon: Option<String>,
    pub asal: Asal,
}

#[async_trait]
pub trait UbahProfil: Send + Sync {
    async fn jalankan(&self, cmd: UbahProfilCommand) -> Result<(), IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct GantiSandiCommand {
    pub pemanggil: SesiPemanggil,
    pub lama: SecretString,
    pub baru: SecretString,
    pub asal: Asal,
}

/// Change the password. The calling session goes on with new tokens, every other one ends.
#[async_trait]
pub trait GantiSandi: Send + Sync {
    async fn jalankan(&self, cmd: GantiSandiCommand) -> Result<SesiTerbit, IdentitasError>;
}

/// Secret to put into an authenticator app.
#[derive(Debug, Clone)]
pub struct RahasiaMfa {
    pub base32: SecretString,
    /// `otpauth://` address, the content of the QR code.
    pub uri: SecretString,
}

/// Make a new secret. Nothing is switched on until [`AktifkanMfa`]; calling it again replaces the secret.
#[async_trait]
pub trait SiapkanMfa: Send + Sync {
    async fn jalankan(&self, pengguna_id: Uuid, asal: Asal) -> Result<RahasiaMfa, IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct AktifkanMfaCommand {
    pub pemanggil: SesiPemanggil,
    pub kode: SecretString,
    pub asal: Asal,
}

#[derive(Debug, Clone)]
pub struct MfaAktif {
    pub kode_cadangan: Vec<SecretString>,
    pub sesi: SesiTerbit,
}

/// Switch the second step on with a first code. Sessions change as in [`GantiSandi`].
#[async_trait]
pub trait AktifkanMfa: Send + Sync {
    async fn jalankan(&self, cmd: AktifkanMfaCommand) -> Result<MfaAktif, IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct KonfirmasiSandiCommand {
    pub pengguna_id: Uuid,
    pub sandi: SecretString,
    pub asal: Asal,
}

/// Replace every backup code.
#[async_trait]
pub trait KodeCadanganBaru: Send + Sync {
    async fn jalankan(&self, cmd: KonfirmasiSandiCommand) -> Result<Vec<SecretString>, IdentitasError>;
}

#[async_trait]
pub trait NonaktifkanMfa: Send + Sync {
    async fn jalankan(&self, cmd: KonfirmasiSandiCommand) -> Result<(), IdentitasError>;
}

/// Start of a passkey ceremony. `tantangan` works once and names the state kept here; `opsi` is for the browser.
#[derive(Debug, Clone)]
pub struct AwalPasskey {
    pub tantangan: SecretString,
    pub opsi: Value,
}

#[derive(Debug, Clone)]
pub struct DaftarPasskeyCommand {
    pub pengguna_id: Uuid,
    pub tantangan: SecretString,
    /// Answer of the device, as the browser gives it.
    pub jawaban: Value,
    pub nama: Option<String>,
    pub asal: Asal,
}

/// Enrol the device in use. Only for a signed-in owner who gives the password again.
#[async_trait]
pub trait DaftarPasskey: Send + Sync {
    async fn mulai(&self, cmd: KonfirmasiSandiCommand) -> Result<AwalPasskey, IdentitasError>;
    async fn jalankan(&self, cmd: DaftarPasskeyCommand) -> Result<Passkey, IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct MasukPasskeyCommand {
    pub tantangan: SecretString,
    pub jawaban: Value,
    pub asal: Asal,
}

/// Sign in with an enrolled device. It proves the device and its owner, so no second step follows.
#[async_trait]
pub trait MasukPasskey: Send + Sync {
    fn is_aktif(&self) -> bool;
    async fn mulai(&self) -> Result<AwalPasskey, IdentitasError>;
    async fn jalankan(&self, cmd: MasukPasskeyCommand) -> Result<SesiTerbit, IdentitasError>;
}

#[async_trait]
pub trait KelolaPasskey: Send + Sync {
    async fn daftar(&self, pengguna_id: Uuid) -> Result<Vec<Passkey>, IdentitasError>;
    /// A passkey of someone else does not exist for the caller.
    async fn hapus(&self, pengguna_id: Uuid, id: Uuid, asal: Asal) -> Result<(), IdentitasError>;
}

/// A live session, and whether it is the calling one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SesiSaya {
    pub sesi: SesiAktif,
    pub is_saat_ini: bool,
}

#[async_trait]
pub trait DaftarSesi: Send + Sync {
    async fn jalankan(&self, pemanggil: SesiPemanggil) -> Result<Vec<SesiSaya>, IdentitasError>;
}

/// End one other session of the caller. A session of someone else does not exist for them.
#[async_trait]
pub trait CabutSesi: Send + Sync {
    async fn jalankan(
        &self,
        pemanggil: SesiPemanggil,
        sesi_id: Uuid,
        asal: Asal,
    ) -> Result<(), IdentitasError>;
}

/// End every session but the calling one, and tell how many.
#[async_trait]
pub trait CabutSesiLain: Send + Sync {
    async fn jalankan(&self, pemanggil: SesiPemanggil, asal: Asal) -> Result<usize, IdentitasError>;
}

#[derive(Debug, Clone)]
pub struct RiwayatQuery {
    pub pengguna_id: Uuid,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HalamanRiwayat<T> {
    pub isi: Vec<T>,
    pub next_cursor: Option<String>,
}

/// Sign-ins, failed ones, sign-outs, and the last refresh of each session.
#[async_trait]
pub trait RiwayatMasuk: Send + Sync {
    async fn jalankan(&self, q: RiwayatQuery) -> Result<HalamanRiwayat<Kejadian>, IdentitasError>;
}

#[async_trait]
pub trait RiwayatAktivitas: Send + Sync {
    async fn jalankan(&self, q: RiwayatQuery) -> Result<HalamanRiwayat<Aktivitas>, IdentitasError>;
}
