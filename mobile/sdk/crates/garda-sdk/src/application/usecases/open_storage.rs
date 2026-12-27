use std::sync::Arc;

use uuid::Uuid;

use crate::application::ports::{LocalStorage, RandomSource, StorageFactory, TokenVault};
use crate::domain::error::{ErrorKind, SdkError};

/// Opens the storage of an account with the key from the vault. The key is created on the phone, one per account.
pub struct OpenStorage {
    pub factory: Arc<dyn StorageFactory>,
    pub random: Arc<dyn RandomSource>,
}

impl std::fmt::Debug for OpenStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OpenStorage")
    }
}

impl OpenStorage {
    pub async fn execute(
        &self,
        vault: &dyn TokenVault,
        account_id: Uuid,
    ) -> Result<Arc<dyn LocalStorage>, SdkError> {
        let name = format!("database_key.{account_id}");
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
        self.factory.open(account_id, &key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::testing::{FakeRandomSource, FakeStorageFactory, FakeTokenVault};

    fn use_case(factory: &Arc<FakeStorageFactory>) -> OpenStorage {
        OpenStorage {
            factory: factory.clone(),
            random: Arc::new(FakeRandomSource),
        }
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
