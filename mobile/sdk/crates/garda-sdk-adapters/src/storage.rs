//! Encrypted SQLite (SQLCipher), one file per account.

mod installation;
mod migrations;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use garda_sdk::application::ports::{CacheEntry, LocalStorage, StorageFactory};
use garda_sdk::domain::error::{ErrorKind, SdkError};
use garda_sdk::domain::secret::Secret;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use uuid::Uuid;

pub use installation::installation_id;

fn storage_error(error: &rusqlite::Error) -> SdkError {
    SdkError::local(match error.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => ErrorKind::StorageFull,
        Some(ErrorCode::NotADatabase) => ErrorKind::StorageKeyLost,
        _ => ErrorKind::Storage,
    })
}

pub struct SqliteStorage(Mutex<Connection>);

impl std::fmt::Debug for SqliteStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SqliteStorage")
    }
}

impl SqliteStorage {
    fn open(path: &Path, key: &Secret) -> Result<Self, SdkError> {
        let hex_key = key.expose();
        if hex_key.len() != 64 || !hex_key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SdkError::local(ErrorKind::StorageKeyLost));
        }
        let mut db = Connection::open(path).map_err(|e| storage_error(&e))?;
        let prepare = |db: &Connection| -> rusqlite::Result<String> {
            db.busy_timeout(Duration::from_secs(5))?;
            db.pragma_update(None, "key", format!("x'{hex_key}'"))?;
            // A wrong key only shows when the first page is read.
            db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
            db.pragma_update(None, "journal_mode", "WAL")?;
            db.query_row("PRAGMA cipher_version", [], |row| row.get(0))
                .optional()
                .map(Option::unwrap_or_default)
        };
        // SQLite without SQLCipher silently ignores `key`.
        if prepare(&db).map_err(|e| storage_error(&e))?.is_empty() {
            return Err(SdkError::local(ErrorKind::Storage));
        }
        migrations::migrate(&mut db, migrations::MIGRATIONS)?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // Every write is one statement or transaction, so the data is intact even if the previous lock holder failed.
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl LocalStorage for SqliteStorage {
    fn read_cache(&self, source: &str) -> Result<Option<CacheEntry>, SdkError> {
        let db = self.db();
        let mut statement = db
            .prepare_cached("SELECT body, etag, server_time FROM cache WHERE source = ?1")
            .map_err(|e| storage_error(&e))?;
        let row = statement.query_row([source], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)?))
        });
        let row = row.optional().map_err(|e| storage_error(&e))?;
        Ok(row.and_then(|(body, etag, ms)| {
            let server_time = chrono::DateTime::from_timestamp_millis(ms)?;
            Some(CacheEntry {
                body,
                etag,
                server_time,
            })
        }))
    }

    fn write_cache(&self, source: &str, entry: &CacheEntry) -> Result<(), SdkError> {
        let result = self.db().execute(
            "INSERT INTO cache (source, body, etag, server_time) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (source) DO UPDATE SET body = excluded.body, etag = excluded.etag,
                                                server_time = excluded.server_time",
            params![
                source,
                entry.body,
                entry.etag,
                entry.server_time.timestamp_millis()
            ],
        );
        result.map(|_| ()).map_err(|e| storage_error(&e))
    }
}

/// Private app folder that holds the file of every account.
#[derive(Debug, Clone)]
pub struct SqliteStorageFactory(pub PathBuf);

impl SqliteStorageFactory {
    fn path(&self, account_id: Uuid) -> PathBuf {
        self.0.join(format!("account-{account_id}.db"))
    }
}

impl StorageFactory for SqliteStorageFactory {
    fn exists(&self, account_id: Uuid) -> bool {
        self.path(account_id).exists()
    }

    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError> {
        std::fs::create_dir_all(&self.0).map_err(|_| SdkError::local(ErrorKind::Storage))?;
        Ok(Arc::new(SqliteStorage::open(&self.path(account_id), key)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::SystemRandom;
    use chrono::Utc;
    use garda_sdk::application::ports::RandomSource;

    /// Temporary folder, removed on drop.
    pub(super) struct TempDir(pub PathBuf);
    impl TempDir {
        pub fn new() -> Self {
            let path = std::env::temp_dir().join(format!("garda-sdk-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn cache(body: &str) -> CacheEntry {
        let server_time = chrono::DateTime::from_timestamp_millis(Utc::now().timestamp_millis()).unwrap();
        CacheEntry {
            body: body.into(),
            etag: Some("\"e\"".into()),
            server_time,
        }
    }

    #[test]
    fn data_is_unreadable_without_its_key() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.clone());
        let (account_id, key) = (Uuid::from_u128(1), SystemRandom.generate_key().unwrap());
        let storage = factory.open(account_id, &key).unwrap();
        let entry = cache("CANARY-SECRET");
        storage.write_cache("tugas", &cache("old")).unwrap();
        storage.write_cache("tugas", &entry).unwrap();
        assert_eq!(storage.read_cache("tugas").unwrap(), Some(entry.clone()));
        assert_eq!(storage.read_cache("other").unwrap(), None);
        // Includes the WAL file, while the database is still open.
        for file in std::fs::read_dir(&dir.0).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap();
            for text in [&b"CANARY-SECRET"[..], b"SQLite format 3", b"tugas"] {
                assert!(!bytes.windows(text.len()).any(|w| w == text));
            }
        }
        drop(storage);
        let wrong = factory
            .open(account_id, &SystemRandom.generate_key().unwrap())
            .err()
            .unwrap();
        assert_eq!(wrong.kind, ErrorKind::StorageKeyLost);
        assert_eq!(
            factory.open(account_id, &Secret::new("")).err().unwrap().kind,
            ErrorKind::StorageKeyLost
        );
        assert_eq!(
            factory
                .open(account_id, &key)
                .unwrap()
                .read_cache("tugas")
                .unwrap(),
            Some(entry)
        );
    }

    #[test]
    fn accounts_do_not_share_a_file() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.join("not/yet"));
        let key = SystemRandom.generate_key().unwrap();
        factory
            .open(Uuid::from_u128(1), &key)
            .unwrap()
            .write_cache("tugas", &cache("first"))
            .unwrap();
        assert!(factory.exists(Uuid::from_u128(1)) && !factory.exists(Uuid::from_u128(2)));
        assert_eq!(
            factory
                .open(Uuid::from_u128(2), &key)
                .unwrap()
                .read_cache("tugas")
                .unwrap(),
            None
        );
    }
}
