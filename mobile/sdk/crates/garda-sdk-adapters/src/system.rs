use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use garda_sdk::application::ports::{Clock, RandomSource};
use garda_sdk::domain::error::{ErrorKind, SdkError};
use garda_sdk::domain::secret::Secret;

#[derive(Debug, Clone, Copy)]
pub struct SystemClock;

#[async_trait]
impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

/// Random source of the operating system.
#[derive(Debug, Clone, Copy)]
pub struct SystemRandom;

impl RandomSource for SystemRandom {
    fn generate_key(&self) -> Result<Secret, SdkError> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| SdkError::local(ErrorKind::Vault))?;
        Ok(Secret::new(
            bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
        ))
    }

    fn random_below(&self, limit: u64) -> u64 {
        // Without randomness the retry delays are only not spread out.
        getrandom::u64().unwrap_or_default() % limit.max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_256_random_bits() {
        let (a, b) = (
            SystemRandom.generate_key().unwrap(),
            SystemRandom.generate_key().unwrap(),
        );
        assert_ne!(a, b);
        assert!(a.expose().len() == 64 && a.expose().bytes().all(|c| c.is_ascii_hexdigit()));
        assert!((0..100).all(|_| SystemRandom.random_below(3) < 3) && SystemRandom.random_below(0) == 0);
    }
}
