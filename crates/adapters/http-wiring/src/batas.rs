//! Requests per minute: how many, counted where, and read from the environment.
//!
//! People share addresses (an office behind one router, phones behind one operator), so an address gets the room of many
//! and each account a limit of its own. Guessing a password is limited by address, more strictly, and locks the account.

use http_core::RateScope;

/// Limits of the web API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatasWeb {
    /// Signed-in requests of one address. An open dashboard asks some 6 to 11 times a minute by itself.
    pub per_ip: u64,
    pub per_pengguna: u64,
    /// Requests to the admin routes of one address.
    pub admin_per_ip: u64,
}

impl Default for BatasWeb {
    fn default() -> Self {
        Self { per_ip: 3000, per_pengguna: 600, admin_per_ip: 600 }
    }
}

/// Limits of an API whose clients share addresses, in counts of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatasLaju {
    pub per_ip: u64,
    pub per_pengguna: u64,
    /// Sign-in attempts per address. An account locks itself after a few wrong passwords, whatever this is.
    pub masuk_per_ip: u64,
}

/// Counter and limit of `scope` for one address. `masuk` is the limit of sign-in on the web.
pub(crate) fn batas_ip(
    scope: RateScope,
    mobile: Option<BatasLaju>,
    web: BatasWeb,
    masuk: u64,
) -> (&'static str, u64) {
    match (scope, mobile) {
        (RateScope::AuthCredentialsIp, Some(b)) => ("mobile:rl:masuk", b.masuk_per_ip),
        (RateScope::AuthSsoIp, Some(b)) => ("mobile:rl:sso", b.masuk_per_ip),
        (RateScope::UserOrIp, Some(b)) => ("mobile:rl:user", b.per_ip),
        (RateScope::GlobalIp, Some(b)) => ("mobile:rl:global", b.per_ip),
        (RateScope::AuthCredentialsIp, None) => ("apiv2:rl:auth_cred", masuk),
        (RateScope::AuthSsoIp, None) => ("apiv2:rl:auth_sso", masuk.max(10)),
        (RateScope::UserOrIp, None) => ("apiv2:rl:user", web.per_ip),
        (RateScope::GlobalIp, None) => ("apiv2:rl:global", 600),
        (RateScope::StaffAndIp, _) => ("apiv2:rl:admin", web.admin_per_ip),
        (RateScope::WebhookProviderIp, _) => ("apiv2:rl:webhook", 60),
    }
}

/// Counter and limit of one account.
pub(crate) fn batas_akun(mobile: Option<BatasLaju>, web: BatasWeb) -> (&'static str, u64) {
    mobile.map_or(("apiv2:rl:akun", web.per_pengguna), |b| ("mobile:rl:akun", b.per_pengguna))
}

/// A limit from the environment, `bawaan` when it is empty. A wrong value stops the start.
pub fn per_menit(baca: impl Fn(&str) -> Option<String>, nama: &str, bawaan: u64) -> Result<u64, String> {
    let Some(v) = baca(nama).filter(|v| !v.trim().is_empty()) else {
        return Ok(bawaan);
    };
    let n = v.trim().parse().ok().filter(|n| *n > 0);
    n.ok_or_else(|| format!("{nama} harus bilangan bulat lebih dari 0: {v}"))
}

impl BatasWeb {
    pub fn dari(baca: impl Fn(&str) -> Option<String>) -> Result<Self, String> {
        let b = Self::default();
        Ok(Self {
            per_ip: per_menit(&baca, "API_RATE_LIMIT_IP_PER_MENIT", b.per_ip)?,
            per_pengguna: per_menit(&baca, "API_RATE_LIMIT_PENGGUNA_PER_MENIT", b.per_pengguna)?,
            admin_per_ip: per_menit(&baca, "API_RATE_LIMIT_ADMIN_PER_MENIT", b.admin_per_ip)?,
        })
    }

    pub fn from_env() -> Result<Self, String> {
        Self::dari(|nama| std::env::var(nama).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOBILE: BatasLaju = BatasLaju { per_ip: 12_000, per_pengguna: 300, masuk_per_ip: 60 };
    const SEMUA: [RateScope; 6] = [
        RateScope::AuthCredentialsIp,
        RateScope::AuthSsoIp,
        RateScope::UserOrIp,
        RateScope::GlobalIp,
        RateScope::StaffAndIp,
        RateScope::WebhookProviderIp,
    ];

    #[test]
    fn an_office_has_room_and_guessing_passwords_does_not() {
        let web = BatasWeb::default();
        assert_eq!(batas_ip(RateScope::UserOrIp, None, web, 10), ("apiv2:rl:user", 3000));
        assert_eq!(batas_akun(None, web), ("apiv2:rl:akun", 600));
        // Whatever the other limits are, sign-in on the web keeps its own.
        let longgar = BatasWeb { per_ip: 100_000, per_pengguna: 100_000, admin_per_ip: 100_000 };
        for scope in [RateScope::AuthCredentialsIp, RateScope::AuthSsoIp] {
            assert_eq!(batas_ip(scope, None, longgar, 10), batas_ip(scope, None, web, 10));
            assert_eq!(batas_ip(scope, None, web, 10).1, 10);
        }
    }

    #[test]
    fn phones_behind_an_operator_and_the_web_never_share_a_count() {
        let web = BatasWeb::default();
        for scope in &SEMUA[..4] {
            assert_ne!(batas_ip(*scope, Some(MOBILE), web, 10).0, batas_ip(*scope, None, web, 10).0);
        }
        assert_ne!(batas_akun(Some(MOBILE), web).0, batas_akun(None, web).0);
        assert_eq!(batas_ip(RateScope::AuthCredentialsIp, Some(MOBILE), web, 10).1, 60);
        // No two scopes share one either.
        let nama: std::collections::HashSet<_> = SEMUA.iter().map(|s| batas_ip(*s, None, web, 10).0).collect();
        assert_eq!(nama.len(), SEMUA.len());
    }

    #[test]
    fn limits_of_the_web_come_from_the_environment() {
        assert_eq!(BatasWeb::dari(|_| None), Ok(BatasWeb::default()));
        assert_eq!(BatasWeb::dari(|_| Some(" ".into())), Ok(BatasWeb::default()));
        let b = BatasWeb::dari(|n| (n == "API_RATE_LIMIT_IP_PER_MENIT").then(|| "5000".into()));
        assert_eq!(b, Ok(BatasWeb { per_ip: 5000, ..BatasWeb::default() }));
        for salah in ["0", "-1", "banyak"] {
            assert!(BatasWeb::dari(|_| Some(salah.into())).is_err(), "{salah}");
        }
    }
}
