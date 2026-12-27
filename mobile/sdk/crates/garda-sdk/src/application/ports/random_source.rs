use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

pub trait RandomSource: Send + Sync {
    /// 256 random bits as 64 hex digits.
    fn generate_key(&self) -> Result<Secret, SdkError>;
    /// Random number below `limit`, to spread retry delays.
    fn random_below(&self, limit: u64) -> u64;
}
