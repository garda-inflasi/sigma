use garda_sdk::domain::error::{ErrorKind, SdkError};
use rusqlite::Connection;

use super::storage_error;

/// One entry per schema version. Never change a released entry; append the next change.
pub const MIGRATIONS: &[&str] = &[
    "CREATE TABLE cache (
       source TEXT PRIMARY KEY,
       body BLOB NOT NULL,
       etag TEXT,
       server_time INTEGER NOT NULL
     ) STRICT;",
    "CREATE TABLE queued_entries (
       local_id TEXT PRIMARY KEY,
       recorded_at INTEGER NOT NULL,
       body TEXT NOT NULL
     ) STRICT;
     CREATE INDEX queued_entries_by_time ON queued_entries (recorded_at);
     CREATE TABLE queued_jobs (
       id TEXT PRIMARY KEY,
       created_at INTEGER NOT NULL,
       body TEXT NOT NULL
     ) STRICT;
     CREATE TABLE settings (
       name TEXT PRIMARY KEY,
       content TEXT NOT NULL
     ) STRICT;",
    "CREATE TABLE photo_cache (
       entry_id TEXT NOT NULL,
       size TEXT NOT NULL,
       body BLOB NOT NULL,
       etag TEXT,
       used_at INTEGER NOT NULL,
       PRIMARY KEY (entry_id, size)
     ) STRICT;",
];

/// Runs all missing steps in one transaction: either all succeed, or the old file stays as it was.
pub fn migrate(db: &mut Connection, steps: &[&str]) -> Result<(), SdkError> {
    let mut run = || -> rusqlite::Result<bool> {
        let transaction = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let version: usize =
            transaction.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0))? as usize;
        // A file from a newer app: leave it alone.
        let Some(missing) = steps.get(version..) else {
            return Ok(false);
        };
        for step in missing {
            transaction.execute_batch(step)?;
        }
        transaction.pragma_update(None, "user_version", steps.len() as u32)?;
        transaction.commit()?;
        Ok(true)
    };
    match run() {
        Ok(true) => Ok(()),
        Ok(false) => Err(SdkError::local(ErrorKind::Storage)),
        Err(e) => Err(storage_error(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version_and_tables(db: &Connection) -> (u32, i64) {
        let version = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        (
            version,
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |r| r.get(0),
            )
            .unwrap(),
        )
    }

    #[test]
    fn a_failed_migration_leaves_the_old_file_untouched() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &["CREATE TABLE a (x)"]).unwrap();
        db.execute("INSERT INTO a VALUES (1)", []).unwrap();
        let failing_steps = [
            "CREATE TABLE a (x)",
            "CREATE TABLE b (x); DROP TABLE a;",
            "NOT SQL",
        ];
        assert!(migrate(&mut db, &failing_steps).is_err());
        assert_eq!(version_and_tables(&db), (1, 1));
        assert_eq!(
            db.query_row("SELECT x FROM a", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );

        migrate(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        migrate(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        assert_eq!(version_and_tables(&db), (2, 2));
    }

    #[test]
    fn a_file_from_a_newer_app_is_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        migrate(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        assert!(migrate(&mut db, &["CREATE TABLE a (x)"]).is_err());
        assert_eq!(version_and_tables(&db), (2, 2));
    }
}
