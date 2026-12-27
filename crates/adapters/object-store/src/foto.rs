//! Files of the photo evidence: in the bucket, or in a folder when there is none.

use std::future::Future;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use kernel::RepoError;
use lapangan::application::ports::outbound::PenyimpananFoto;
use lapangan::validate_storage_key;
use object_store::path::Path as ObjPath;
use object_store::{ObjectStore, ObjectStoreExt};

use crate::S3ArchiveReader;

/// The client of the bucket keeps retrying for minutes; nobody waits that long for a photo.
const MAKS_TUNGGU: Duration = Duration::from_secs(10);

fn mati(apa: &str, e: impl std::fmt::Display) -> RepoError {
    tracing::error!(galat = %e, "penyimpanan foto: {apa} gagal");
    RepoError::Unavailable(format!("penyimpanan foto: {apa} gagal"))
}

async fn dibatasi<T>(apa: &str, kerja: impl Future<Output = Result<T, RepoError>>) -> Result<T, RepoError> {
    tokio::time::timeout(MAKS_TUNGGU, kerja).await.unwrap_or_else(|e| Err(mati(apa, e)))
}

fn aman(kunci: &str) -> Result<(), RepoError> {
    validate_storage_key(kunci).map_err(|e| RepoError::Internal(e.to_string()))
}

#[derive(Debug)]
pub struct FotoS3 {
    store: Arc<dyn ObjectStore>,
}

impl FotoS3 {
    pub fn new(s3: &S3ArchiveReader) -> Self {
        Self { store: s3.store.clone() }
    }
}

fn objek(kunci: &str) -> Result<ObjPath, RepoError> {
    aman(kunci)?;
    Ok(ObjPath::from(format!("lapangan/foto/{kunci}")))
}

#[async_trait]
impl PenyimpananFoto for FotoS3 {
    async fn simpan(&self, kunci: &str, isi: Arc<[u8]>) -> Result<(), RepoError> {
        let objek = objek(kunci)?;
        dibatasi("simpan", async {
            let isi = bytes::Bytes::from_owner(isi);
            self.store.put(&objek, isi.into()).await.map_err(|e| mati("simpan", e))?;
            Ok(())
        })
        .await
    }

    async fn ambil(&self, kunci: &str) -> Result<Option<Vec<u8>>, RepoError> {
        let objek = objek(kunci)?;
        dibatasi("ambil", async {
            match self.store.get(&objek).await {
                Ok(ada) => Ok(Some(ada.bytes().await.map_err(|e| mati("ambil", e))?.to_vec())),
                Err(object_store::Error::NotFound { .. }) => Ok(None),
                Err(e) => Err(mati("ambil", e)),
            }
        })
        .await
    }

    async fn hapus(&self, kunci: &str) -> Result<(), RepoError> {
        let objek = objek(kunci)?;
        dibatasi("hapus", async {
            match self.store.delete(&objek).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
                Err(e) => Err(mati("hapus", e)),
            }
        })
        .await
    }

    fn nama(&self) -> &'static str {
        "s3"
    }
}

#[derive(Debug, Clone)]
pub struct FotoLokal {
    dir: PathBuf,
}

impl FotoLokal {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
}

#[async_trait]
impl PenyimpananFoto for FotoLokal {
    async fn simpan(&self, kunci: &str, isi: Arc<[u8]>) -> Result<(), RepoError> {
        aman(kunci)?;
        tokio::fs::create_dir_all(&self.dir).await.map_err(|e| mati("simpan", e))?;
        tokio::fs::write(self.dir.join(kunci), isi).await.map_err(|e| mati("simpan", e))
    }

    async fn ambil(&self, kunci: &str) -> Result<Option<Vec<u8>>, RepoError> {
        aman(kunci)?;
        match tokio::fs::read(self.dir.join(kunci)).await {
            Ok(isi) => Ok(Some(isi)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(mati("ambil", e)),
        }
    }

    async fn hapus(&self, kunci: &str) -> Result<(), RepoError> {
        aman(kunci)?;
        match tokio::fs::remove_file(self.dir.join(kunci)).await {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(mati("hapus", e)),
            _ => Ok(()),
        }
    }

    fn nama(&self) -> &'static str {
        "local"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn both_storages_keep_the_bytes_and_know_what_is_missing() {
        let dir = std::env::temp_dir().join(format!("garda-foto-{}", std::process::id()));
        let s3 = S3ArchiveReader::in_memory("uji");
        let semua: [Box<dyn PenyimpananFoto>; 2] = [Box::new(FotoLokal::new(dir.clone())), Box::new(FotoS3::new(&s3))];
        for p in semua {
            assert_eq!(p.ambil("a.jpg").await, Ok(None), "{}", p.nama());
            p.hapus("a.jpg").await.unwrap();
            p.simpan("a.jpg", b"isi"[..].into()).await.unwrap();
            assert_eq!(p.ambil("a.jpg").await, Ok(Some(b"isi".to_vec())));
            p.hapus("a.jpg").await.unwrap();
            assert_eq!(p.ambil("a.jpg").await, Ok(None));
            for kunci in ["../a.jpg", "/a.jpg", ""] {
                assert!(p.simpan(kunci, b"isi"[..].into()).await.is_err(), "{kunci}");
                assert!(p.ambil(kunci).await.is_err(), "{kunci}");
            }
        }
        // Where the web has always put them.
        FotoS3::new(&s3).simpan("b.jpg", b"b"[..].into()).await.unwrap();
        assert_eq!(s3.get_bytes("lapangan/foto/b.jpg").await.unwrap(), b"b");
        tokio::fs::write(&dir.join("berkas"), b"x").await.unwrap();
        let mati = FotoLokal::new(dir.join("berkas"));
        assert!(matches!(mati.simpan("a.jpg", b"x"[..].into()).await, Err(RepoError::Unavailable(_))));
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
