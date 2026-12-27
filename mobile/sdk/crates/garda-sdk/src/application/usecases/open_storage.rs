use std::collections::HashMap;
use std::sync::Arc;

use async_lock::Mutex;
use uuid::Uuid;

use crate::application::ports::{LocalStorage, RandomSource, StorageFactory, TokenVault};
use crate::domain::error::{ErrorKind, SdkError};

/// Opens the storage of an account with the key from the vault, once per process. The key is created on the phone, one per
/// account.
pub struct OpenStorage {
    factory: Arc<dyn StorageFactory>,
    random: Arc<dyn RandomSource>,
    /// Held while opening, so two callers never create two keys.
    opened: Mutex<HashMap<Uuid, Arc<dyn LocalStorage>>>,
}

impl std::fmt::Debug for OpenStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenStorage")
    }
}

fn key_name(account_id: Uuid) -> String {
    format!("database_key.{account_id}")
}

impl OpenStorage {
    pub fn new(factory: Arc<dyn StorageFactory>, random: Arc<dyn RandomSource>) -> Self {
        Self {
            factory,
            random,
            opened: Mutex::default(),
        }
    }

    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
    ) -> Result<Arc<dyn LocalStorage>, SdkError> {
        let mut opened = self.opened.lock().await;
        if let Some(storage) = opened.get(&account_id) {
            return Ok(storage.clone());
        }
        let name = key_name(account_id);
        let key = match vault.read(&name).await? {
            Some(key) => key,
            // A new key would not open the old file, which may hold prices that were not sent yet.
            None if self.factory.exists(account_id) => {
                return Err(SdkError::local(ErrorKind::StorageKeyLost));
            }
            None => {
                let key = self.random.generate_key()?;
                vault.write(&name, &key).await?;
                key
            }
        };
        let storage = self.factory.open(account_id, &key)?;
        opened.insert(account_id, storage.clone());
        Ok(storage)
    }

    /// Deletes the key, then the files.
    pub(crate) async fn erase(&self, vault: &dyn TokenVault, account_id: Uuid) -> Result<(), SdkError> {
        let mut opened = self.opened.lock().await;
        opened.remove(&account_id);
        vault.delete(&key_name(account_id)).await?;
        self.factory.erase(account_id)
    }

    /// For signing in: a file whose key is gone would lock the officer out forever, so it is set aside. The second value
    /// tells whether that happened.
    pub async fn execute_or_start_over(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
    ) -> Result<(Arc<dyn LocalStorage>, bool), SdkError> {
        match self.execute(vault, account_id).await {
            Err(error) if error.kind == ErrorKind::StorageKeyLost => {
                self.factory.set_aside(account_id)?;
                Ok((self.execute(vault, account_id).await?, true))
            }
            result => Ok((result?, false)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::testing::{FakeRandomSource, FakeStorageFactory, FakeTokenVault};

    fn use_case(factory: &Arc<FakeStorageFactory>) -> OpenStorage {
        OpenStorage::new(factory.clone(), Arc::new(FakeRandomSource))
    }

    #[tokio::test]
    async fn each_account_gets_one_key_that_is_stored_before_use() {
        let (factory, vault) = (Arc::new(FakeStorageFactory::default()), FakeTokenVault::default());
        let (first_account, second_account) = (Uuid::from_u128(1), Uuid::from_u128(2));
        for account_id in [first_account, second_account, first_account] {
            use_case(&factory).execute(&vault, account_id).await.unwrap();
        }
        assert_eq!(vault.write_count(), 2);

        vault.reject_writes();
        assert!(
            use_case(&factory)
                .execute(&vault, Uuid::from_u128(3))
                .await
                .is_err()
        );
        assert!(
            !factory.exists(Uuid::from_u128(3)),
            "no file without a stored key"
        );
    }

    #[tokio::test]
    async fn a_lost_key_never_replaces_an_existing_file() {
        let factory = Arc::new(FakeStorageFactory::default());
        let account_id = Uuid::from_u128(1);
        use_case(&factory)
            .execute(&FakeTokenVault::default(), account_id)
            .await
            .unwrap();
        let empty = FakeTokenVault::default();
        assert_eq!(
            use_case(&factory)
                .execute(&empty, account_id)
                .await
                .err()
                .unwrap()
                .kind,
            ErrorKind::StorageKeyLost
        );
        assert_eq!(empty.write_count(), 0);
    }
}
