use chrono::{DateTime, Utc};
use kernel::{ImpersonatedBy, ImpersonationClaim, SecretString, TokenClaims};
use uuid::Uuid;

use super::sesi::UMUR_AKSES_DETIK;

/// Account as sign-in needs it. Secrets are wrapped, so printing one shows nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Akun {
    pub id: Uuid,
    pub nama: String,
    pub email: String,
    pub peran: String,
    pub lembaga: Option<String>,
    pub kabupaten_kode: Option<String>,
    pub is_aktif: bool,
    pub wajib_ganti_password: bool,
    pub mfa_aktif: bool,
    pub mfa_wajib: bool,
    /// Absent for an account that only signs in with Google or was never activated.
    pub sandi: Option<SecretString>,
    pub totp: Option<Totp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totp {
    /// Sealed; only the cryptography port can open it.
    pub rahasia: SecretString,
    /// Time step of the last accepted code: no code of it or before it is accepted again.
    pub langkah_terakhir: i64,
}

impl Akun {
    pub fn wajib_setup_mfa(&self) -> bool {
        self.mfa_wajib && !self.mfa_aktif
    }
}

/// E-mail as it is counted and looked up.
pub fn email_baku(email: &str) -> String {
    email.trim().to_ascii_lowercase()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metode {
    Sandi,
    Google,
    Passkey,
}

impl Metode {
    pub fn nama(self) -> &'static str {
        match self {
            Self::Sandi => "password",
            Self::Google => "sso_google",
            Self::Passkey => "passkey",
        }
    }

    pub fn dari_nama(nama: &str) -> Self {
        if nama == Self::Google.nama() {
            Self::Google
        } else {
            Self::Sandi
        }
    }
}

/// A running impersonation: who is really acting behind the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImpersonasiBerjalan {
    pub id: Uuid,
    pub pelaku_id: Uuid,
    pub pelaku_nama: String,
    pub pelaku_email: String,
    pub pelaku_peran: String,
    pub mulai: DateTime<Utc>,
    pub sampai: Option<DateTime<Utc>>,
}

/// Claims of an access token. Issuer, audience and token id are filled in by whoever signs it.
pub fn klaim(
    akun: &Akun,
    izin: Vec<String>,
    sesi_id: Uuid,
    metode: Option<Metode>,
    sekarang: DateTime<Utc>,
) -> TokenClaims {
    let iat = sekarang.timestamp();
    TokenClaims {
        user_id: akun.id.to_string(),
        role: akun.peran.clone(),
        permissions: izin,
        wajib_ganti_password: akun.wajib_ganti_password,
        wajib_setup_mfa: akun.wajib_setup_mfa(),
        sid: Some(sesi_id.to_string()),
        metode_login: metode.map(|m| m.nama().into()),
        name: Some(akun.nama.clone()),
        email: Some(akun.email.clone()),
        org: akun.lembaga.clone(),
        kab: akun.kabupaten_kode.clone(),
        imp: None,
        iss: String::new(),
        aud: Vec::new(),
        exp: iat + UMUR_AKSES_DETIK,
        iat: Some(iat),
        jti: None,
    }
}

/// Turn `klaim` of the target account into a token that also names who is acting. It never outlives the impersonation,
/// and the forced steps are left out: they belong to the owner of the account.
pub fn klaim_impersonasi(mut klaim: TokenClaims, imp: &ImpersonasiBerjalan) -> TokenClaims {
    klaim.wajib_ganti_password = false;
    klaim.wajib_setup_mfa = false;
    klaim.metode_login = Some("impersonation".into());
    if let Some(sampai) = imp.sampai {
        klaim.exp = klaim.exp.min(sampai.timestamp());
    }
    klaim.imp = Some(ImpersonationClaim {
        id: imp.id.to_string(),
        by: ImpersonatedBy {
            user_id: imp.pelaku_id.to_string(),
            name: imp.pelaku_nama.clone(),
            email: imp.pelaku_email.clone(),
            role: imp.pelaku_peran.clone(),
        },
        started_at: imp.mulai.timestamp(),
    });
    klaim
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_carry_the_gates_and_an_impersonation_ends_the_token_early() {
        let akun = Akun {
            id: Uuid::from_u128(7),
            nama: "N".into(),
            email: "n@x".into(),
            peran: "OPS_MAHASISWA".into(),
            lembaga: None,
            kabupaten_kode: None,
            is_aktif: true,
            wajib_ganti_password: true,
            mfa_aktif: false,
            mfa_wajib: true,
            sandi: Some(SecretString::new("hash-rahasia")),
            totp: None,
        };
        assert!(!format!("{akun:?}").contains("hash-rahasia"));
        let kini = DateTime::from_timestamp(1000, 0).unwrap();
        let k = klaim(&akun, vec![], Uuid::nil(), Some(Metode::Google), kini);
        assert!(k.wajib_ganti_password && k.wajib_setup_mfa);
        assert_eq!((k.exp, k.metode_login.as_deref()), (1900, Some("sso_google")));
        let imp = ImpersonasiBerjalan {
            id: Uuid::nil(),
            pelaku_id: Uuid::nil(),
            pelaku_nama: String::new(),
            pelaku_email: String::new(),
            pelaku_peran: String::new(),
            mulai: kini,
            sampai: DateTime::from_timestamp(1200, 0),
        };
        let k = klaim_impersonasi(k, &imp);
        assert!(!k.wajib_ganti_password && !k.wajib_setup_mfa && k.imp.is_some());
        assert_eq!(k.exp, 1200);
        assert_eq!(email_baku("  Budi@X.ID "), "budi@x.id");
    }
}
