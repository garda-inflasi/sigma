//! Downloaded photos. They live in the encrypted file, because plain ones could be read by other tools.

use chrono::{DateTime, Utc};
use garda_sdk::application::ports::CachedPhoto;
use garda_sdk::domain::error::SdkError;
use rusqlite::{Connection, OptionalExtension, params};

use super::storage_error;

pub fn read(
    db: &Connection,
    entry_id: &str,
    size: &str,
    now: DateTime<Utc>,
) -> Result<Option<CachedPhoto>, SdkError> {
    db.query_row(
        "UPDATE photo_cache SET used_at = ?3 WHERE entry_id = ?1 AND size = ?2 RETURNING body, etag",
        params![entry_id, size, now.timestamp_millis()],
        |row| {
            Ok(CachedPhoto {
                bytes: row.get(0)?,
                etag: row.get(1)?,
            })
        },
    )
    .optional()
    .map_err(|e| storage_error(&e))
}

pub fn write(
    db: &mut Connection,
    entry_id: &str,
    size: &str,
    photo: &CachedPhoto,
    now: DateTime<Utc>,
    limit_bytes: u64,
) -> Result<(), SdkError> {
    let mut run = || -> rusqlite::Result<()> {
        let transaction = db.transaction()?;
        transaction.execute(
            "INSERT OR REPLACE INTO photo_cache (entry_id, size, body, etag, used_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![entry_id, size, photo.bytes, photo.etag, now.timestamp_millis()],
        )?;
        transaction.execute(
            "DELETE FROM photo_cache WHERE rowid IN (
               SELECT id FROM (
                 SELECT rowid AS id, sum(length(body)) OVER (ORDER BY used_at DESC, rowid DESC) AS total
                 FROM photo_cache
               ) WHERE total > ?1
             )",
            [i64::try_from(limit_bytes).unwrap_or(i64::MAX)],
        )?;
        transaction.commit()
    };
    run().map_err(|e| storage_error(&e))
}

pub fn forget(db: &Connection, entry_id: &str) -> Result<(), SdkError> {
    db.execute("DELETE FROM photo_cache WHERE entry_id = ?1", [entry_id])
        .map(|_| ())
        .map_err(|e| storage_error(&e))
}
