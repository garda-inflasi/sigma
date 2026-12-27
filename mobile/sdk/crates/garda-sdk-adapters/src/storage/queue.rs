//! Queue tables and photo files. The JSON holds what only the SDK reads; columns exist where SQL needs them.

use std::path::Path;

use garda_sdk::application::ports::StorageChange;
use garda_sdk::domain::error::{ErrorKind, SdkError};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{file_error, storage_error};

fn to_json(value: &impl Serialize) -> Result<String, SdkError> {
    serde_json::to_string(value).map_err(|_| SdkError::local(ErrorKind::Storage))
}

/// A row that no longer decodes is an error, never a silently missing price.
pub fn read_all<T: DeserializeOwned>(db: &Connection, sql: &str) -> Result<Vec<T>, SdkError> {
    let mut statement = db.prepare_cached(sql).map_err(|e| storage_error(&e))?;
    let rows = statement
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| storage_error(&e))?;
    rows.map(|row| {
        let json = row.map_err(|e| storage_error(&e))?;
        serde_json::from_str(&json).map_err(|_| SdkError::local(ErrorKind::Storage))
    })
    .collect()
}

pub fn read_value(db: &Connection, key: &str) -> Result<Option<String>, SdkError> {
    db.query_row("SELECT content FROM settings WHERE name = ?1", [key], |row| {
        row.get(0)
    })
    .optional()
    .map_err(|e| storage_error(&e))
}

pub fn commit(db: &mut Connection, changes: &[StorageChange]) -> Result<(), SdkError> {
    let transaction = db.transaction().map_err(|e| storage_error(&e))?;
    for change in changes {
        let result = match change {
            StorageChange::PutEntry(entry) => transaction.execute(
                "INSERT INTO queued_entries (local_id, recorded_at, body) VALUES (?1, ?2, ?3)
                 ON CONFLICT (local_id) DO UPDATE SET recorded_at = excluded.recorded_at, body = excluded.body",
                params![
                    entry.local_id.to_string(),
                    entry.recorded_at.timestamp_millis(),
                    to_json(entry)?
                ],
            ),
            StorageChange::RemoveEntry(id) => {
                transaction.execute("DELETE FROM queued_entries WHERE local_id = ?1", [id.to_string()])
            }
            StorageChange::PutJob(job) => transaction.execute(
                "INSERT INTO queued_jobs (id, created_at, body) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET created_at = excluded.created_at, body = excluded.body",
                params![job.id.to_string(), job.created_at.timestamp_millis(), to_json(job)?],
            ),
            StorageChange::RemoveJob(id) => {
                transaction.execute("DELETE FROM queued_jobs WHERE id = ?1", [id.to_string()])
            }
            StorageChange::SetValue(key, Some(value)) => transaction.execute(
                "INSERT INTO settings (name, content) VALUES (?1, ?2)
                 ON CONFLICT (name) DO UPDATE SET content = excluded.content",
                [*key, value],
            ),
            StorageChange::SetValue(key, None) => {
                transaction.execute("DELETE FROM settings WHERE name = ?1", [key])
            }
        };
        result.map_err(|e| storage_error(&e))?;
    }
    transaction.commit().map_err(|e| storage_error(&e))
}

/// Only names this SDK makes itself, so a name can never lead outside the folder.
fn checked_name(name: &str) -> Result<&str, SdkError> {
    let is_plain = !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
        && !name.starts_with('.');
    if is_plain {
        Ok(name)
    } else {
        Err(SdkError::local(ErrorKind::Storage))
    }
}

pub fn import_photo(folder: &Path, source: &Path, name: &str) -> Result<(), SdkError> {
    let target = folder.join(checked_name(name)?);
    std::fs::create_dir_all(folder).map_err(|e| file_error(&e))?;
    if let Err(e) = std::fs::copy(source, &target) {
        // A copy that stopped halfway must not stay behind.
        let _ = std::fs::remove_file(&target);
        return Err(file_error(&e));
    }
    Ok(())
}

pub fn read_photo(folder: &Path, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
    match std::fs::read(folder.join(checked_name(name)?)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(file_error(&e)),
    }
}

pub fn delete_photo(folder: &Path, name: &str) -> Result<(), SdkError> {
    match std::fs::remove_file(folder.join(checked_name(name)?)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(file_error(&e)),
        _ => Ok(()),
    }
}

pub fn photo_names(folder: &Path) -> Result<Vec<String>, SdkError> {
    let files = match std::fs::read_dir(folder) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(file_error(&e)),
    };
    files
        .map(|file| {
            let file = file.map_err(|e| file_error(&e))?;
            Ok(file.file_name().to_string_lossy().into_owned())
        })
        .collect()
}
