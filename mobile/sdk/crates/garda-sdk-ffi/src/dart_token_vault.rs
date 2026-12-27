use std::sync::Arc;

use flutter_rust_bridge::DartFnFuture;
use garda_sdk::application::ports::TokenVault;
use garda_sdk::domain::error::{ErrorKind, SdkError};
use garda_sdk::domain::secret::Secret;

/// Answer of a vault callback. Dart catches its own exceptions: one that crosses the bridge would end the call.
#[derive(Debug)]
pub enum VaultAnswer {
    /// `None` when there is nothing under that key.
    Done(Option<String>),
    Failed,
}

pub type VaultRead = dyn Fn(String) -> DartFnFuture<VaultAnswer> + Send + Sync;
pub type VaultWrite = dyn Fn(String, Option<String>) -> DartFnFuture<VaultAnswer> + Send + Sync;

/// Keychain or Keystore, run by Dart in the isolate that opened the SDK.
#[derive(Clone)]
pub struct DartTokenVault {
    pub read: Arc<VaultRead>,
    /// Writing `None` deletes the key.
    pub write: Arc<VaultWrite>,
}

fn unwrap_answer(answer: VaultAnswer) -> Result<Option<Secret>, SdkError> {
    match answer {
        VaultAnswer::Done(value) => Ok(value.map(Secret::new)),
        VaultAnswer::Failed => Err(SdkError::local(ErrorKind::Vault)),
    }
}

#[async_trait::async_trait]
impl TokenVault for DartTokenVault {
    async fn read(&self, key: &str) -> Result<Option<Secret>, SdkError> {
        unwrap_answer((self.read)(key.into()).await)
    }
    async fn write(&self, key: &str, value: &Secret) -> Result<(), SdkError> {
        unwrap_answer((self.write)(key.into(), Some(value.expose().into())).await).map(|_| ())
    }
    async fn delete(&self, key: &str) -> Result<(), SdkError> {
        unwrap_answer((self.write)(key.into(), None).await).map(|_| ())
    }
}
