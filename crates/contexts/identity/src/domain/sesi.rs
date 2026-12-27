//! A session is one device signed in. Its id is the `family_id` of its refresh tokens and the `sid` claim of its
//! access tokens; it lives while one of its tokens does.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

/// Life of an access token.
pub const UMUR_AKSES_DETIK: i64 = 15 * 60;
/// Life of the token between a password and a second step.
pub const UMUR_TANTANGAN_DETIK: i64 = 5 * 60;
/// A rotated token presented again within this window is a second tab refreshing at the same moment.
pub const TENGGANG_REFRESH_DETIK: i64 = 10;
/// Longest life of a session that acts for another account, whatever the client.
const IMPERSONASI_MAKS_JAM: i64 = 24;
/// Longest user agent stored.
const MAKS_USER_AGENT: usize = 512;
const MAKS_NAMA_PERANGKAT: usize = 100;

/// Application a session belongs to. A session is only extended by the API of its own client.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Klien {
    #[default]
    Web,
    Mobile,
}

impl Klien {
    pub fn kode(self) -> &'static str {
        match self {
            Self::Web => "WEB",
            Self::Mobile => "MOBILE",
        }
    }

    /// Hours a session lives after its last refresh.
    pub fn umur_jam(self) -> i64 {
        match self {
            Self::Web => 24,
            Self::Mobile => 30 * 24,
        }
    }
}

/// The phone as it describes itself: for display and push tokens, never for rights.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Perangkat {
    pub id: Option<Uuid>,
    pub nama: Option<String>,
    pub platform: Option<String>,
    pub versi_app: Option<String>,
}

fn singkat(teks: &str, maks: usize) -> Option<String> {
    let teks: String = teks
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(maks)
        .collect();
    Some(teks).filter(|t| !t.is_empty())
}

impl Perangkat {
    pub fn bernama(self, nama: Option<&str>) -> Self {
        Self {
            nama: nama.and_then(|n| singkat(n, MAKS_NAMA_PERANGKAT)),
            ..self
        }
    }

    /// What this request says, and what the session already knew where it says nothing.
    #[must_use]
    pub fn atau(self, lama: Self) -> Self {
        Self {
            id: self.id.or(lama.id),
            nama: self.nama.or(lama.nama),
            platform: self.platform.or(lama.platform),
            versi_app: self.versi_app.or(lama.versi_app),
        }
    }
}

/// Where a request came from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Asal {
    pub ip: Option<String>,
    pub user_agent: Option<String>,
    pub klien: Klien,
    pub perangkat: Perangkat,
}

impl Asal {
    pub fn new(ip: Option<&str>, user_agent: Option<&str>) -> Self {
        Self {
            ip: ip.map(ToOwned::to_owned),
            user_agent: user_agent.and_then(|ua| singkat(ua, MAKS_USER_AGENT)),
            ..Self::default()
        }
    }

    pub fn dari(self, klien: Klien) -> Self {
        Self { klien, ..self }
    }
}

/// Impersonation a session belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SesiImpersonasi {
    pub id: Uuid,
    pub sampai: Option<DateTime<Utc>>,
}

/// A stored refresh token, found by its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenTersimpan {
    pub id: i64,
    pub pengguna_id: Uuid,
    pub sesi_id: Uuid,
    pub kedaluwarsa: DateTime<Utc>,
    pub dicabut: Option<DateTime<Utc>>,
    /// When it was exchanged for the next one.
    pub diputar: Option<DateTime<Utc>>,
    pub sesi_mulai: DateTime<Utc>,
    pub impersonasi: Option<SesiImpersonasi>,
    pub perangkat: Perangkat,
    pub kota: Option<String>,
}

/// State of the session of a token that was exchanged before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeadaanSesi {
    pub is_hidup: bool,
    /// The token that would replace this one is stored and has never been used.
    pub is_pengganti_utuh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeputusanRefresh {
    /// Store the new token in place of the old one.
    Putar,
    /// The replacement was stored before but never used, so its answer was lost. Send it again.
    KirimUlang,
    /// Simultaneous refresh within the grace window: only a new access token may be issued.
    AksesSaja,
    /// An old token used again is a stolen one: end the whole session.
    CabutSesi,
    Tolak(&'static str),
}

pub fn putuskan_refresh(
    klien: Klien,
    token: &TokenTersimpan,
    sesi: KeadaanSesi,
    sekarang: DateTime<Utc>,
) -> KeputusanRefresh {
    use KeputusanRefresh as K;
    let Some(diputar) = token.diputar else {
        return if token.dicabut.is_some() || token.kedaluwarsa <= sekarang {
            K::Tolak("refresh token telah dicabut atau kedaluwarsa")
        } else {
            K::Putar
        };
    };
    if !sesi.is_hidup {
        K::Tolak("sesi sudah berakhir")
    } else if klien == Klien::Mobile && sesi.is_pengganti_utuh {
        K::KirimUlang
    } else if sekarang - diputar <= Duration::seconds(TENGGANG_REFRESH_DETIK) {
        K::AksesSaja
    } else {
        K::CabutSesi
    }
}

/// End of a token issued now: by its client, but never after the impersonation it belongs to.
pub fn kedaluwarsa_token(
    klien: Klien,
    impersonasi: Option<SesiImpersonasi>,
    sekarang: DateTime<Utc>,
) -> DateTime<Utc> {
    let Some(imp) = impersonasi else {
        return sekarang + Duration::hours(klien.umur_jam());
    };
    let akhir = sekarang + Duration::hours(klien.umur_jam().min(IMPERSONASI_MAKS_JAM));
    imp.sampai.map_or(akhir, |sampai| sampai.min(akhir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pada(detik: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_800_000_000 + detik, 0).unwrap()
    }

    fn token(diputar: Option<i64>, dicabut: Option<i64>) -> TokenTersimpan {
        TokenTersimpan {
            id: 1,
            pengguna_id: Uuid::nil(),
            sesi_id: Uuid::nil(),
            kedaluwarsa: pada(1000),
            dicabut: dicabut.map(pada),
            diputar: diputar.map(pada),
            sesi_mulai: pada(0),
            impersonasi: None,
            perangkat: Perangkat::default(),
            kota: None,
        }
    }

    #[test]
    fn a_refresh_token_is_exchanged_once_and_a_late_reuse_ends_the_session() {
        use KeputusanRefresh as K;
        let hidup = KeadaanSesi {
            is_hidup: true,
            is_pengganti_utuh: false,
        };
        let utuh = KeadaanSesi {
            is_pengganti_utuh: true,
            ..hidup
        };
        let mati = KeadaanSesi::default();
        let putar = |klien, t: &TokenTersimpan, sesi, detik| putuskan_refresh(klien, t, sesi, pada(detik));
        let baru = token(None, None);
        assert_eq!(putar(Klien::Web, &baru, mati, 999), K::Putar);
        assert!(matches!(putar(Klien::Web, &baru, mati, 1000), K::Tolak(_)));
        assert!(matches!(
            putar(Klien::Web, &token(None, Some(5)), hidup, 6),
            K::Tolak(_)
        ));

        let lama = token(Some(100), Some(100));
        for klien in [Klien::Web, Klien::Mobile] {
            assert_eq!(putar(klien, &lama, hidup, 110), K::AksesSaja);
            assert_eq!(putar(klien, &lama, hidup, 111), K::CabutSesi);
            assert!(matches!(putar(klien, &lama, mati, 101), K::Tolak(_)));
        }
        // On a phone the answer may be lost for hours; the web has no way to ask for the same token again.
        assert_eq!(putar(Klien::Mobile, &lama, utuh, 900), K::KirimUlang);
        assert_eq!(putar(Klien::Web, &lama, utuh, 900), K::CabutSesi);
    }

    #[test]
    fn a_session_never_outlives_its_impersonation() {
        let akhir = |klien, imp| (kedaluwarsa_token(klien, imp, pada(0)) - pada(0)).num_hours();
        let imp = |sampai: Option<i64>| {
            Some(SesiImpersonasi {
                id: Uuid::nil(),
                sampai: sampai.map(pada),
            })
        };
        assert_eq!((akhir(Klien::Web, None), akhir(Klien::Mobile, None)), (24, 720));
        assert_eq!(akhir(Klien::Mobile, imp(None)), 24);
        assert_eq!(akhir(Klien::Mobile, imp(Some(7200))), 2);
    }

    #[test]
    fn a_device_keeps_what_the_request_does_not_repeat() {
        let lama = Perangkat {
            versi_app: Some("1.0.0".into()),
            ..Perangkat::default().bernama(Some("  Galaxy\n A54 "))
        };
        let kini = Perangkat {
            versi_app: Some("1.1.0".into()),
            ..Perangkat::default()
        }
        .atau(lama);
        assert_eq!(
            (kini.nama.as_deref(), kini.versi_app.as_deref()),
            (Some("Galaxy A54"), Some("1.1.0"))
        );
        assert_eq!(Perangkat::default().bernama(Some("  ")).nama, None);
    }
}
