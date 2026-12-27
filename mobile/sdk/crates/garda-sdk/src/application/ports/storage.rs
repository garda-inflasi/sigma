use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::error::SdkError;
use crate::domain::secret::Secret;

/// Last content of one data source, for use when offline.
#[derive(Clone, PartialEq, Eq)]
pub struct CacheEntry {
    /// JSON of `data`.
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub server_time: DateTime<Utc>,
}

impl std::fmt::Debug for CacheEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CacheEntry({} bytes, {})", self.body.len(), self.server_time)
    }
}

/// Storage of one account.
pub trait LocalStorage: Send + Sync {
    fn read_cache(&self, source: &str) -> Result<Option<CacheEntry>, SdkError>;
    fn write_cache(&self, source: &str, entry: &CacheEntry) -> Result<(), SdkError>;
}

pub trait StorageFactory: Send + Sync {
    /// Whether the file of this account is already on the phone.
    fn exists(&self, account_id: Uuid) -> bool;
    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError>;
}
