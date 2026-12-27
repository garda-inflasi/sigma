//! Environment variables that only the mobile API reads. A wrong value stops the start.

use std::env;

use http_mobile::versi::{KebijakanVersi, VersiPlatform};
use http_wiring::{BatasLaju, per_menit};

fn platform(awalan: &str) -> Result<VersiPlatform, String> {
    let baca = |nama: &str| env::var(format!("{awalan}_{nama}")).ok();
    VersiPlatform::baru(
        baca("MIN_VERSION").as_deref(),
        baca("LATEST_VERSION").as_deref(),
        baca("STORE_URL").as_deref(),
        baca("PESAN").as_deref(),
    )
    .map_err(|e| format!("{awalan}_*: {e}"))
}

/// Minimum and latest version per platform; without values nothing is blocked.
pub fn versi() -> Result<KebijakanVersi, String> {
    let kebijakan = KebijakanVersi {
        android: platform("MOBILE_ANDROID")?,
        ios: platform("MOBILE_IOS")?,
    };
    for (nama, v) in [("android", &kebijakan.android), ("ios", &kebijakan.ios)] {
        if v.memblokir_tanpa_tautan() {
            tracing::info!(
                platform = nama,
                "versi minimum tanpa STORE_URL: aplikasi lama diblokir tanpa tautan unduh"
            );
        }
    }
    Ok(kebijakan)
}

/// Mobile operators put many phones behind one address (CGNAT): room for about 200 officers who send their prices at the
/// same time, each with some 60 requests a minute, and for 30 who sign in with a 2FA code. One account, whatever its
/// address, stays at its own limit and locks itself after five wrong passwords.
fn batas_dari(baca: impl Fn(&str) -> Option<String>) -> Result<BatasLaju, String> {
    Ok(BatasLaju {
        per_ip: per_menit(&baca, "MOBILE_RATE_LIMIT_IP_PER_MENIT", 12_000)?,
        per_pengguna: per_menit(&baca, "MOBILE_RATE_LIMIT_PENGGUNA_PER_MENIT", 300)?,
        masuk_per_ip: per_menit(&baca, "MOBILE_RATE_LIMIT_MASUK_PER_MENIT", 60)?,
    })
}

pub fn batas_laju() -> Result<BatasLaju, String> {
    batas_dari(|nama| env::var(nama).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BAWAAN: BatasLaju = BatasLaju {
        per_ip: 12_000,
        per_pengguna: 300,
        masuk_per_ip: 60,
    };

    #[test]
    fn a_forgotten_variable_leaves_room_for_phones_that_share_an_address() {
        assert_eq!(batas_dari(|_| None), Ok(BAWAAN));
        // Compose passes an empty string for what is not set.
        assert_eq!(batas_dari(|_| Some(String::new())), Ok(BAWAAN));
    }

    #[test]
    fn each_limit_is_changed_by_its_own_variable() {
        let hanya = |nama: &'static str| batas_dari(move |n| (n == nama).then(|| " 25 ".into()));
        assert_eq!(
            hanya("MOBILE_RATE_LIMIT_MASUK_PER_MENIT"),
            Ok(BatasLaju {
                masuk_per_ip: 25,
                ..BAWAAN
            })
        );
        assert_eq!(
            hanya("MOBILE_RATE_LIMIT_IP_PER_MENIT"),
            Ok(BatasLaju { per_ip: 25, ..BAWAAN })
        );
        assert_eq!(
            hanya("MOBILE_RATE_LIMIT_PENGGUNA_PER_MENIT"),
            Ok(BatasLaju {
                per_pengguna: 25,
                ..BAWAAN
            })
        );
        for salah in ["0", "-5", "enam puluh"] {
            let galat = batas_dari(|n| (n == "MOBILE_RATE_LIMIT_MASUK_PER_MENIT").then(|| salah.into()));
            assert!(galat.is_err_and(|e| e.contains("MOBILE_RATE_LIMIT_MASUK_PER_MENIT")));
        }
    }
}
