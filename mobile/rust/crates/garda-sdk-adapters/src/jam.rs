use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use garda_sdk::application::ports::{Jam, PembuatId};
use garda_sdk::domain::galat::{Galat, Jenis};
use garda_sdk::domain::rahasia::Rahasia;

#[derive(Debug, Clone, Copy)]
pub struct JamSistem;

#[async_trait]
impl Jam for JamSistem {
    fn sekarang(&self) -> DateTime<Utc> {
        Utc::now()
    }
    async fn tidur(&self, lama: Duration) {
        tokio::time::sleep(lama).await;
    }
}

/// Sumber acak sistem operasi.
#[derive(Debug, Clone, Copy)]
pub struct IdAcak;

impl PembuatId for IdAcak {
    fn kunci(&self) -> Result<Rahasia, Galat> {
        let mut byte = [0u8; 32];
        getrandom::fill(&mut byte).map_err(|_| Galat::lokal(Jenis::Brankas))?;
        Ok(Rahasia::baru(
            byte.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        ))
    }

    fn acak(&self, batas: u64) -> u64 {
        // Tanpa sumber acak, jeda hanya tidak tersebar.
        getrandom::u64().unwrap_or_default() % batas.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_256_random_bits() {
        let (a, b) = (IdAcak.kunci().unwrap(), IdAcak.kunci().unwrap());
        assert_ne!(a, b);
        assert!(a.buka().len() == 64 && a.buka().bytes().all(|c| c.is_ascii_hexdigit()));
        assert!((0..100).all(|_| IdAcak.acak(3) < 3) && IdAcak.acak(0) == 0);
    }
}
