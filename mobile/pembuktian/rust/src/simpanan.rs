use std::path::Path;

use rusqlite::{Connection, params};

/// Harga yang menunggu dikirim: `local_id`, isi JSON.
pub type Menunggu = (String, String);

pub struct Simpanan(Connection);

impl Simpanan {
    /// `kunci` 64 digit hex. Kunci yang salah gagal di sini, bukan di kueri pertama.
    pub fn buka(berkas: &Path, kunci: &str) -> Result<Self, String> {
        if kunci.len() != 64 || !kunci.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("kunci DB bukan 256 bit".into());
        }
        let buka = || -> rusqlite::Result<Connection> {
            let db = Connection::open(berkas)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            db.pragma_update(None, "key", format!("x'{kunci}'"))?;
            db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
            db.pragma_update(None, "journal_mode", "WAL")?;
            db.execute_batch(
                "CREATE TABLE IF NOT EXISTS antrean (local_id TEXT PRIMARY KEY, isi TEXT NOT NULL,
                                                     harga_id TEXT, galat TEXT);",
            )?;
            Ok(db)
        };
        buka().map(Self).map_err(|e| format!("DB: {e}"))
    }

    /// Versi SQLCipher; kosong berarti SQLite biasa, tanpa enkripsi.
    pub fn versi_cipher(&self) -> String {
        let versi = self.0.query_row("PRAGMA cipher_version", [], |r| r.get::<_, String>(0));
        versi.unwrap_or_default()
    }

    pub fn simpan(&self, local_id: &str, isi: &str) -> Result<(), String> {
        let hasil = self.0.execute("INSERT INTO antrean (local_id, isi) VALUES (?1, ?2)", params![local_id, isi]);
        hasil.map(|_| ()).map_err(|e| format!("DB: {e}"))
    }

    pub fn menunggu(&self) -> Result<Vec<Menunggu>, String> {
        let baca = || -> rusqlite::Result<Vec<Menunggu>> {
            let mut q = self.0.prepare("SELECT local_id, isi FROM antrean WHERE harga_id IS NULL AND galat IS NULL")?;
            let baris = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            baris.collect()
        };
        baca().map_err(|e| format!("DB: {e}"))
    }

    pub fn selesai(&self, local_id: &str, harga_id: Option<&str>, galat: Option<&str>) -> Result<(), String> {
        let hasil = self.0.execute(
            "UPDATE antrean SET harga_id = ?2, galat = ?3 WHERE local_id = ?1",
            params![local_id, harga_id, galat],
        );
        hasil.map(|_| ()).map_err(|e| format!("DB: {e}"))
    }
}
