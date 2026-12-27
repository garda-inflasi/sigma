use async_trait::async_trait;

use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Keychain or Keystore, run by Dart. Passed per call because its callbacks die with the isolate that owns them.
#[async_trait]
pub trait TokenVault: Send + Sync {
    /// `Ok(None)` when it was never written.
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError>;
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError>;
    /// Succeeds when there is nothing to delete.
    async fn delete(&self, key: &str) -> Result<(), SdkError>;
}
