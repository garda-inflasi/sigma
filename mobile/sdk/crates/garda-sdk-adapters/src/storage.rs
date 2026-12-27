//! Encrypted SQLite (SQLCipher), one file per account.

mod installation;
mod migrations;
mod photo_cache;
mod queue;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use garda_sdk::application::ports::{CacheEntry, CachedPhoto, LocalStorage, StorageChange, StorageFactory};
use garda_sdk::domain::error::{ErrorKind, SdkError};
use garda_sdk::domain::queued_entry::{QueuedEntry, QueuedJob};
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

pub(crate) fn file_error(error: &std::io::Error) -> SdkError {
    SdkError::local(if error.kind() == std::io::ErrorKind::StorageFull {
        ErrorKind::StorageFull
    } else {
        ErrorKind::Storage
    })
}

pub struct SqliteStorage {
    db: Mutex<Connection>,
    photo_folder: PathBuf,
}

impl std::fmt::Debug for SqliteStorage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SqliteStorage")
    }
}

impl SqliteStorage {
    fn open(path: &Path, photo_folder: PathBuf, key: &Secret) -> Result<Self, SdkError> {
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
        Ok(Self {
            db: Mutex::new(db),
            photo_folder,
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // Every write is one statement or transaction, so the data is intact even if the previous lock holder failed.
        self.db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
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

    fn entries(&self) -> Result<Vec<QueuedEntry>, SdkError> {
        queue::read_all(
            &self.db(),
            "SELECT body FROM queued_entries ORDER BY recorded_at, rowid",
        )
    }

    fn jobs(&self) -> Result<Vec<QueuedJob>, SdkError> {
        queue::read_all(
            &self.db(),
            "SELECT body FROM queued_jobs ORDER BY created_at, rowid",
        )
    }

    fn read_value(&self, key: &'static str) -> Result<Option<String>, SdkError> {
        queue::read_value(&self.db(), key)
    }

    fn commit(&self, changes: &[StorageChange]) -> Result<(), SdkError> {
        queue::commit(&mut self.db(), changes)
    }

    fn import_photo(&self, source: &Path, name: &str) -> Result<(), SdkError> {
        queue::import_photo(&self.photo_folder, source, name)
    }

    fn read_photo(&self, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        queue::read_photo(&self.photo_folder, name)
    }

    fn delete_photo(&self, name: &str) -> Result<(), SdkError> {
        queue::delete_photo(&self.photo_folder, name)
    }

    fn photo_names(&self) -> Result<Vec<String>, SdkError> {
        queue::photo_names(&self.photo_folder)
    }

    fn photo_path(&self, name: &str) -> String {
        self.photo_folder.join(name).display().to_string()
    }

    fn read_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        now: DateTime<Utc>,
    ) -> Result<Option<CachedPhoto>, SdkError> {
        photo_cache::read(&self.db(), entry_id, size, now)
    }

    fn write_cached_photo(
        &self,
        entry_id: &str,
        size: &'static str,
        photo: &CachedPhoto,
        now: DateTime<Utc>,
        limit_bytes: u64,
    ) -> Result<(), SdkError> {
        photo_cache::write(&mut self.db(), entry_id, size, photo, now, limit_bytes)
    }

    fn forget_cached_photo(&self, entry_id: &str) -> Result<(), SdkError> {
        photo_cache::forget(&self.db(), entry_id)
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

    fn set_aside(&self, account_id: Uuid) -> Result<(), SdkError> {
        let path = self.path(account_id);
        for suffix in ["", "-wal", "-shm"] {
            let from = PathBuf::from(format!("{}{suffix}", path.display()));
            let to = PathBuf::from(format!("{}.unreadable{suffix}", path.display()));
            match std::fs::rename(from, to) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(file_error(&e)),
                _ => {}
            }
        }
        // Nothing refers to these photos any more, so the next clean-up would delete them.
        let photos = self.0.join(format!("photos-{account_id}"));
        let _ = std::fs::rename(&photos, photos.with_extension("unreadable"));
        Ok(())
    }

    fn erase(&self, account_id: Uuid) -> Result<(), SdkError> {
        let is_gone = |result: std::io::Result<()>| match result {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(file_error(&e)),
            _ => Ok(()),
        };
        let path = self.path(account_id);
        for middle in ["", ".unreadable"] {
            for suffix in ["", "-wal", "-shm"] {
                is_gone(std::fs::remove_file(format!(
                    "{}{middle}{suffix}",
                    path.display()
                )))?;
            }
            let photos = self.0.join(format!("photos-{account_id}{middle}"));
            is_gone(std::fs::remove_dir_all(photos))?;
        }
        Ok(())
    }

    fn open(&self, account_id: Uuid, key: &Secret) -> Result<Arc<dyn LocalStorage>, SdkError> {
        std::fs::create_dir_all(&self.0).map_err(|e| file_error(&e))?;
        let photo_folder = self.0.join(format!("photos-{account_id}"));
        Ok(Arc::new(SqliteStorage::open(
            &self.path(account_id),
            photo_folder,
            key,
        )?))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::system::SystemRandom;
    use garda_sdk::application::ports::RandomSource;
    use garda_sdk::domain::price::{PriceAmount, PriceType};
    use garda_sdk::domain::queued_entry::JobKind;
    use garda_sdk::domain::sync_queue::{EntryState, PhotoState};

    /// Temporary folder, removed on drop.
    pub(crate) struct TempDir(pub PathBuf);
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

    fn entry(id: u128, photo_file: Option<&str>) -> QueuedEntry {
        QueuedEntry {
            local_id: Uuid::from_u128(id),
            market_id: "BNA-PNY".into(),
            market_name: "CANARY-MARKET".into(),
            commodity_id: "CBM-KRT".into(),
            commodity_name: "Cabai".into(),
            unit: "kg".into(),
            price_type: PriceType::Retail,
            price: PriceAmount::new(68_000).unwrap(),
            recorded_at: Utc::now(),
            location: None,
            task_id: None,
            state: EntryState::Pending,
            photo_state: PhotoState::None,
            photo_file: photo_file.map(str::to_owned),
            may_be_stored: false,
            is_photo_announced: false,
            server: None,
            resolution: None,
            unanswered: None,
            conflict: None,
            problem: None,
        }
    }

    /// L1: twenty prices with photos, and the app is killed without closing anything.
    #[test]
    fn the_queue_survives_a_kill_and_stays_unreadable() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.join("data"));
        let (account_id, key) = (Uuid::from_u128(1), SystemRandom.generate_key().unwrap());
        let storage = factory.open(account_id, &key).unwrap();
        let source = dir.0.join("camera.jpg");
        std::fs::write(&source, b"photo").unwrap();
        for id in 1..=20 {
            let name = format!("{id}.jpg");
            storage.import_photo(&source, &name).unwrap();
            let entry = entry(id, Some(&name));
            storage
                .commit(&[StorageChange::PutEntry(Box::new(entry))])
                .unwrap();
        }
        // The process dies: no destructor runs, and the files are what the next start finds.
        std::mem::forget(storage);
        let storage = SqliteStorageFactory(dir.0.join("data"))
            .open(account_id, &key)
            .unwrap();
        let entries = storage.entries().unwrap();
        assert_eq!(entries.len(), 20);
        for entry in entries {
            let photo = storage.read_photo(&entry.photo_file.unwrap()).unwrap();
            assert_eq!(photo.as_deref(), Some(&b"photo"[..]));
        }
        for file in std::fs::read_dir(dir.0.join("data")).unwrap() {
            let path = file.unwrap().path();
            if path.is_file() {
                let bytes = std::fs::read(path).unwrap();
                assert!(!bytes.windows(13).any(|window| window == b"CANARY-MARKET"));
            }
        }
    }

    #[test]
    fn changes_are_written_together_or_not_at_all() {
        let dir = TempDir::new();
        let key = SystemRandom.generate_key().unwrap();
        let path = dir.0.join("a.db");
        let storage = SqliteStorage::open(&path, dir.0.join("photos"), &key).unwrap();
        // A full disk, in the middle of the second change.
        let pages: i64 = storage
            .db()
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        storage
            .db()
            .query_row(&format!("PRAGMA max_page_count = {}", pages + 2), [], |_| Ok(()))
            .unwrap();
        let mut large = entry(2, None);
        large.market_name = "x".repeat(100_000);
        let changes = [
            StorageChange::PutEntry(Box::new(entry(1, None))),
            StorageChange::PutEntry(Box::new(large)),
        ];
        assert_eq!(storage.commit(&changes).unwrap_err().kind, ErrorKind::StorageFull);
        assert_eq!(storage.entries().unwrap().len(), 0);
    }

    #[test]
    fn jobs_values_and_removals_are_kept() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.clone());
        let key = SystemRandom.generate_key().unwrap();
        let storage = factory.open(Uuid::from_u128(1), &key).unwrap();
        let job = QueuedJob {
            id: Uuid::from_u128(9),
            kind: JobKind::AcceptCodeOfConduct {
                version: "v1.0".into(),
            },
            created_at: Utc::now(),
        };
        storage
            .commit(&[
                StorageChange::PutEntry(Box::new(entry(1, None))),
                StorageChange::PutJob(job.clone()),
                StorageChange::SetValue("a", Some("1".into())),
            ])
            .unwrap();
        assert_eq!(storage.jobs().unwrap(), std::slice::from_ref(&job));
        assert_eq!(storage.read_value("a").unwrap().as_deref(), Some("1"));
        storage
            .commit(&[
                StorageChange::RemoveEntry(Uuid::from_u128(1)),
                StorageChange::RemoveJob(job.id),
                StorageChange::SetValue("a", None),
            ])
            .unwrap();
        assert!(storage.entries().unwrap().is_empty() && storage.jobs().unwrap().is_empty());
        assert_eq!(storage.read_value("a").unwrap(), None);
    }

    #[test]
    fn erasing_removes_every_file_of_one_account_only() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.join("data"));
        let key = SystemRandom.generate_key().unwrap();
        let (gone, stays) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let source = dir.0.join("camera.jpg");
        std::fs::write(&source, b"photo").unwrap();
        for account_id in [gone, gone, stays] {
            if account_id == gone {
                factory.set_aside(gone).unwrap();
            }
            let storage = factory.open(account_id, &key).unwrap();
            storage.import_photo(&source, "1.jpg").unwrap();
        }
        factory.erase(gone).unwrap();
        factory.erase(gone).unwrap();
        let names: Vec<String> = std::fs::read_dir(dir.0.join("data"))
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        assert!(!names.is_empty());
        assert!(
            names.iter().all(|name| name.contains(&stays.to_string())),
            "{names:?}"
        );
    }

    #[test]
    fn photos_that_were_not_used_make_room() {
        let dir = TempDir::new();
        let key = SystemRandom.generate_key().unwrap();
        let storage = SqliteStorageFactory(dir.0.clone())
            .open(Uuid::from_u128(1), &key)
            .unwrap();
        let at = |seconds| DateTime::from_timestamp(seconds, 0).unwrap();
        let photo = CachedPhoto {
            bytes: vec![7; 40],
            etag: Some("a".into()),
        };
        storage
            .write_cached_photo("1", "thumb", &photo, at(1), 100)
            .unwrap();
        storage
            .write_cached_photo("2", "thumb", &photo, at(2), 100)
            .unwrap();
        assert_eq!(
            storage.read_cached_photo("1", "thumb", at(3)).unwrap(),
            Some(photo.clone())
        );
        storage
            .write_cached_photo("3", "asli", &photo, at(4), 100)
            .unwrap();
        let is_kept = |id, size| storage.read_cached_photo(id, size, at(5)).unwrap().is_some();
        assert_eq!(
            [is_kept("1", "thumb"), is_kept("2", "thumb"), is_kept("3", "asli")],
            [true, false, true]
        );
        storage.forget_cached_photo("3").unwrap();
        assert!(!is_kept("3", "asli"));
    }

    #[test]
    fn a_photo_name_cannot_leave_its_folder() {
        let dir = TempDir::new();
        let factory = SqliteStorageFactory(dir.0.clone());
        let key = SystemRandom.generate_key().unwrap();
        let storage = factory.open(Uuid::from_u128(1), &key).unwrap();
        for name in ["../a.jpg", "a/b.jpg", "", ".hidden", "a\\b"] {
            assert!(storage.import_photo(&dir.0, name).is_err(), "{name}");
            assert!(storage.read_photo(name).is_err() && storage.delete_photo(name).is_err());
        }
        assert_eq!(storage.read_photo("missing.jpg").unwrap(), None);
        storage.delete_photo("missing.jpg").unwrap();
    }
}
