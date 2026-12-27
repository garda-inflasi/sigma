use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::error::SdkError;
use crate::domain::queued_entry::{QueuedEntry, QueuedJob};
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

/// A photo from the server, kept so it need not be downloaded again.
#[derive(Clone, PartialEq, Eq)]
pub struct CachedPhoto {
    pub bytes: Vec<u8>,
    pub etag: Option<String>,
}

impl std::fmt::Debug for CachedPhoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CachedPhoto({} bytes)", self.bytes.len())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StorageChange {
    PutEntry(Box<QueuedEntry>),
    RemoveEntry(Uuid),
    PutJob(QueuedJob),
    RemoveJob(Uuid),
    /// `None` removes it.
    SetValue(&'static str, Option<String>),
}

/// Storage of one account.
pub trait LocalStorage: Send + Sync {
    fn read_cache(&self, source: &str) -> Result<Option<CacheEntry>, SdkError>;
    fn write_cache(&self, source: &str, entry: &CacheEntry) -> Result<(), SdkError>;

    /// Recorded first comes first.
    fn entries(&self) -> Result<Vec<QueuedEntry>, SdkError>;
    /// Asked for first comes first.
    fn jobs(&self) -> Result<Vec<QueuedJob>, SdkError>;
    fn read_value(&self, key: &'static str) -> Result<Option<String>, SdkError>;
    /// All changes, or none.
    fn commit(&self, changes: &[StorageChange]) -> Result<(), SdkError>;

    /// Copies the file at `source` into the photo folder of the account. The caller keeps the source, so a failed save
    /// loses nothing.
    fn import_photo(&self, source: &Path, name: &str) -> Result<(), SdkError>;
    /// `None` when it does not exist.
    fn read_photo(&self, name: &str) -> Result<Option<Vec<u8>>, SdkError>;
    /// Succeeds when there is nothing to delete.
    fn delete_photo(&self, name: &str) -> Result<(), SdkError>;
    fn photo_names(&self) -> Result<Vec<String>, SdkError>;
    /// Where the app can show it from.
    fn photo_path(&self, name: &str) -> String;

    /// Reading counts as using it at `now`.
    fn read_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        now: DateTime<Utc>,
    ) -> Result<Option<CachedPhoto>, SdkError>;
    /// Afterwards the photos that were not used for the longest time go, until all together fit in `limit_bytes`.
    fn write_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        photo: &CachedPhoto,
        now: DateTime<Utc>,
        limit_bytes: u64,
    ) -> Result<(), SdkError>;
    /// All sizes of the photo of one entry.
    fn forget_cached_photo(&self, entry_id: &str) -> Result<(), SdkError>;
}

pub trait StorageFactory: Send + Sync {
    /// Whether the file of this account is already on the phone.
    fn exists(&self, account_id: Uuid) -> bool;
    /// Puts a file that can no longer be read out of the way.
    fn set_aside(&self, account_id: Uuid) -> Result<(), SdkError>;
    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError>;
    /// Deletes every file of this account, also those that were set aside. Succeeds when there is nothing.
    fn erase(&self, account_id: Uuid) -> Result<(), SdkError>;
}
