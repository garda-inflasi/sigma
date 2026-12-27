use garda_sdk::domain::galat::{Galat, Jenis};
use rusqlite::Connection;

use super::galat;

/// Satu butir per versi skema. Butir yang sudah dirilis tidak diubah; perubahan berikutnya ditambahkan di akhir.
pub const MIGRASI: &[&str] = &["CREATE TABLE cache (
       sumber TEXT PRIMARY KEY,
       isi BLOB NOT NULL,
       etag TEXT,
       waktu_server INTEGER NOT NULL
     ) STRICT;"];

/// Semua langkah yang kurang dalam satu transaksi: berhasil seluruhnya, atau berkas lama tetap seperti semula.
pub fn migrasi(db: &mut Connection, langkah: &[&str]) -> Result<(), Galat> {
    let mut jalankan = || -> rusqlite::Result<bool> {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let versi: usize = tx.query_row("PRAGMA user_version", [], |r| r.get::<_, u32>(0))? as usize;
        // Berkas dari aplikasi yang lebih baru: jangan disentuh.
        let Some(kurang) = langkah.get(versi..) else {
            return Ok(false);
        };
        for l in kurang {
            tx.execute_batch(l)?;
        }
        tx.pragma_update(None, "user_version", langkah.len() as u32)?;
        tx.commit()?;
        Ok(true)
    };
    match jalankan() {
        Ok(true) => Ok(()),
        Ok(false) => Err(Galat::lokal(Jenis::Penyimpanan)),
        Err(e) => Err(galat(&e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabel(db: &Connection) -> (u32, i64) {
        let versi = db.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        (
            versi,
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
        migrasi(&mut db, &["CREATE TABLE a (x)"]).unwrap();
        db.execute("INSERT INTO a VALUES (1)", []).unwrap();
        let rusak = [
            "CREATE TABLE a (x)",
            "CREATE TABLE b (x); DROP TABLE a;",
            "BUKAN SQL",
        ];
        assert!(migrasi(&mut db, &rusak).is_err());
        assert_eq!(tabel(&db), (1, 1));
        assert_eq!(
            db.query_row("SELECT x FROM a", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );

        migrasi(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        migrasi(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        assert_eq!(tabel(&db), (2, 2));
    }

    #[test]
    fn a_file_from_a_newer_app_is_refused() {
        let mut db = Connection::open_in_memory().unwrap();
        migrasi(&mut db, &["CREATE TABLE a (x)", "CREATE TABLE b (x)"]).unwrap();
        assert!(migrasi(&mut db, &["CREATE TABLE a (x)"]).is_err());
        assert_eq!(tabel(&db), (2, 2));
    }
}
