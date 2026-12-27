//! SQLite terenkripsi (SQLCipher), satu berkas per akun.

mod pemasangan;
mod skema;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use garda_sdk::application::ports::{Cache, PembukaSimpanan, Simpanan};
use garda_sdk::domain::galat::{Galat, Jenis};
use garda_sdk::domain::rahasia::Rahasia;
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use uuid::Uuid;

pub use pemasangan::id_pemasangan;

fn galat(e: &rusqlite::Error) -> Galat {
    Galat::lokal(match e.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => Jenis::PenyimpananPenuh,
        Some(ErrorCode::NotADatabase) => Jenis::KunciHilang,
        _ => Jenis::Penyimpanan,
    })
}

pub struct SqliteSimpanan(Mutex<Connection>);

impl std::fmt::Debug for SqliteSimpanan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SqliteSimpanan")
    }
}

impl SqliteSimpanan {
    fn buka(berkas: &Path, kunci: &Rahasia) -> Result<Self, Galat> {
        let k = kunci.buka();
        if k.len() != 64 || !k.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Galat::lokal(Jenis::KunciHilang));
        }
        let mut db = Connection::open(berkas).map_err(|e| galat(&e))?;
        let siapkan = |db: &Connection| -> rusqlite::Result<String> {
            db.busy_timeout(Duration::from_secs(5))?;
            db.pragma_update(None, "key", format!("x'{k}'"))?;
            // Kunci yang salah baru ketahuan saat halaman pertama dibaca.
            db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))?;
            db.pragma_update(None, "journal_mode", "WAL")?;
            db.query_row("PRAGMA cipher_version", [], |r| r.get(0))
                .optional()
                .map(Option::unwrap_or_default)
        };
        // SQLite tanpa SQLCipher mengabaikan `key` diam-diam.
        if siapkan(&db).map_err(|e| galat(&e))?.is_empty() {
            return Err(Galat::lokal(Jenis::Penyimpanan));
        }
        skema::migrasi(&mut db, skema::MIGRASI)?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        // Setiap tulisan berupa satu pernyataan atau transaksi, jadi isinya utuh walau pemegang kunci sebelumnya gagal.
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Simpanan for SqliteSimpanan {
    fn baca_cache(&self, sumber: &str) -> Result<Option<Cache>, Galat> {
        let db = self.db();
        let mut q = db
            .prepare_cached("SELECT isi, etag, waktu_server FROM cache WHERE sumber = ?1")
            .map_err(|e| galat(&e))?;
        let baris = q.query_row([sumber], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)?)));
        let baris = baris.optional().map_err(|e| galat(&e))?;
        Ok(baris.and_then(|(isi, etag, ms)| {
            let waktu_server = chrono::DateTime::from_timestamp_millis(ms)?;
            Some(Cache {
                isi,
                etag,
                waktu_server,
            })
        }))
    }

    fn tulis_cache(&self, sumber: &str, c: &Cache) -> Result<(), Galat> {
        let hasil = self.db().execute(
            "INSERT INTO cache (sumber, isi, etag, waktu_server) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (sumber) DO UPDATE SET isi = excluded.isi, etag = excluded.etag,
                                                waktu_server = excluded.waktu_server",
            params![sumber, c.isi, c.etag, c.waktu_server.timestamp_millis()],
        );
        hasil.map(|_| ()).map_err(|e| galat(&e))
    }
}

/// Folder pribadi aplikasi tempat berkas semua akun.
#[derive(Debug, Clone)]
pub struct FolderSimpanan(pub PathBuf);

impl FolderSimpanan {
    fn berkas(&self, akun: Uuid) -> PathBuf {
        self.0.join(format!("akun-{akun}.db"))
    }
}

impl PembukaSimpanan for FolderSimpanan {
    fn ada(&self, akun: Uuid) -> bool {
        self.berkas(akun).exists()
    }

    fn buka(&self, akun: Uuid, kunci: &Rahasia) -> Result<Arc<dyn Simpanan>, Galat> {
        std::fs::create_dir_all(&self.0).map_err(|_| Galat::lokal(Jenis::Penyimpanan))?;
        Ok(Arc::new(SqliteSimpanan::buka(&self.berkas(akun), kunci)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jam::IdAcak;
    use chrono::Utc;
    use garda_sdk::application::ports::PembuatId;

    /// Folder sementara yang dihapus saat selesai.
    pub(super) struct Sementara(pub PathBuf);
    impl Sementara {
        pub fn baru() -> Self {
            let p = std::env::temp_dir().join(format!("garda-sdk-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Sementara {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn cache(isi: &str) -> Cache {
        let waktu_server = chrono::DateTime::from_timestamp_millis(Utc::now().timestamp_millis()).unwrap();
        Cache {
            isi: isi.into(),
            etag: Some("\"e\"".into()),
            waktu_server,
        }
    }

    #[test]
    fn data_is_unreadable_without_its_key() {
        let f = Sementara::baru();
        let folder = FolderSimpanan(f.0.clone());
        let (akun, kunci) = (Uuid::from_u128(1), IdAcak.kunci().unwrap());
        let s = folder.buka(akun, &kunci).unwrap();
        let isi = cache("PENANDA-RAHASIA");
        s.tulis_cache("tugas", &cache("lama")).unwrap();
        s.tulis_cache("tugas", &isi).unwrap();
        assert_eq!(s.baca_cache("tugas").unwrap(), Some(isi.clone()));
        assert_eq!(s.baca_cache("lain").unwrap(), None);
        // Termasuk berkas WAL, selagi DB masih terbuka.
        for b in std::fs::read_dir(&f.0).unwrap() {
            let byte = std::fs::read(b.unwrap().path()).unwrap();
            for teks in [&b"PENANDA-RAHASIA"[..], b"SQLite format 3", b"tugas"] {
                assert!(!byte.windows(teks.len()).any(|w| w == teks));
            }
        }
        drop(s);
        let salah = folder.buka(akun, &IdAcak.kunci().unwrap()).err().unwrap();
        assert_eq!(salah.jenis, Jenis::KunciHilang);
        assert_eq!(
            folder.buka(akun, &Rahasia::baru("")).err().unwrap().jenis,
            Jenis::KunciHilang
        );
        assert_eq!(
            folder.buka(akun, &kunci).unwrap().baca_cache("tugas").unwrap(),
            Some(isi)
        );
    }

    #[test]
    fn accounts_do_not_share_a_file() {
        let f = Sementara::baru();
        let folder = FolderSimpanan(f.0.join("belum/ada"));
        let kunci = IdAcak.kunci().unwrap();
        folder
            .buka(Uuid::from_u128(1), &kunci)
            .unwrap()
            .tulis_cache("tugas", &cache("satu"))
            .unwrap();
        assert!(folder.ada(Uuid::from_u128(1)) && !folder.ada(Uuid::from_u128(2)));
        assert_eq!(
            folder
                .buka(Uuid::from_u128(2), &kunci)
                .unwrap()
                .baca_cache("tugas")
                .unwrap(),
            None
        );
    }
}
