//! Files of the photo evidence: in the bucket, or in a folder when there is none.

use std::future::Future;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use kernel::{KernelError, RepoError};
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

/// Folder of the photo evidence. Photos are the only objects the field APIs write and the retention job removes, so it is
/// always `lapangan` or a folder below it: no setting can point them at the data of the crawler, the models or the backups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderFoto(String);

const AKAR: &str = "lapangan";

impl Default for FolderFoto {
    fn default() -> Self {
        Self(AKAR.into())
    }
}

impl std::fmt::Display for FolderFoto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/", self.0)
    }
}

impl FolderFoto {
    /// `S3_PREFIX_LAPANGAN` as written; blank means `lapangan`. Slashes at the ends and double ones are dropped.
    pub fn baca(teks: Option<&str>) -> Result<Self, KernelError> {
        let teks = teks.unwrap_or_default().trim();
        let bagian: Vec<&str> = teks.split('/').filter(|b| !b.is_empty()).collect();
        let sederhana = |b: &&str| b.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'));
        match bagian.first() {
            None => Ok(Self::default()),
            Some(&AKAR) if bagian.iter().all(sederhana) => Ok(Self(bagian.join("/"))),
            Some(_) => Err(KernelError::Validation(format!(
                "S3_PREFIX_LAPANGAN harus '{AKAR}' atau folder di dalamnya (huruf, angka, - dan _): {teks}"
            ))),
        }
    }

    fn objek(&self, kunci: &str) -> Result<ObjPath, RepoError> {
        aman(kunci)?;
        Ok(ObjPath::from(format!("{}/foto/{kunci}", self.0)))
    }
}

#[derive(Debug)]
pub struct FotoS3 {
    store: Arc<dyn ObjectStore>,
    folder: FolderFoto,
}

impl FotoS3 {
    pub fn new(s3: &S3ArchiveReader) -> Self {
        Self { store: s3.store.clone(), folder: s3.folder_foto.clone() }
    }
}

#[async_trait]
impl PenyimpananFoto for FotoS3 {
    async fn simpan(&self, kunci: &str, isi: Arc<[u8]>) -> Result<(), RepoError> {
        let objek = self.folder.objek(kunci)?;
        dibatasi("simpan", async {
            let isi = bytes::Bytes::from_owner(isi);
            self.store.put(&objek, isi.into()).await.map_err(|e| mati("simpan", e))?;
            Ok(())
        })
        .await
    }

    async fn ambil(&self, kunci: &str) -> Result<Option<Vec<u8>>, RepoError> {
        let objek = self.folder.objek(kunci)?;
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
        let objek = self.folder.objek(kunci)?;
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

    #[test]
    fn every_photo_key_starts_with_the_field_folder() {
        for (teks, akar) in [
            (None, "lapangan/foto/"),
            (Some(""), "lapangan/foto/"),
            (Some(" / "), "lapangan/foto/"),
            (Some("lapangan"), "lapangan/foto/"),
            (Some("/lapangan/"), "lapangan/foto/"),
            (Some("//lapangan//"), "lapangan/foto/"),
            (Some("lapangan//aceh/"), "lapangan/aceh/foto/"),
        ] {
            let folder = FolderFoto::baca(teks).unwrap();
            for kunci in ["a.jpg", "a.thumb.jpg", "x//a.jpg"] {
                let objek = folder.objek(kunci).unwrap().to_string();
                assert!(objek.starts_with(akar) && !objek.contains("//"), "{teks:?} {objek}");
            }
            for kunci in ["../raw/a.jpg", "/a.jpg", "x/../../../a.jpg", "..\\a.jpg", ""] {
                assert!(folder.objek(kunci).is_err(), "{kunci}");
            }
        }
        for salah in ["raw", "foto/lapangan", "lapangan2", "lapangan/../raw", "lapangan\\x", "s3://b/lapangan", "."] {
            assert!(FolderFoto::baca(Some(salah)).is_err(), "{salah}");
        }
    }

    #[tokio::test]
    async fn removing_a_photo_leaves_everything_outside_the_folder() {
        let s3 = S3ArchiveReader::in_memory("uji").dengan_folder_foto(FolderFoto::baca(Some("lapangan/aceh/")).unwrap());
        let lain = ["a.jpg", "foto/a.jpg", "raw/a.jpg", "backup/a.jpg", "lapangan/foto/a.jpg", "gold/foto/a.jpg"];
        for k in lain {
            s3.put_bytes(k, b"lain".to_vec()).await.unwrap();
        }
        let foto = FotoS3::new(&s3);
        foto.simpan("a.jpg", b"foto"[..].into()).await.unwrap();
        assert_eq!(s3.get_bytes("lapangan/aceh/foto/a.jpg").await.unwrap(), b"foto");
        foto.hapus("a.jpg").await.unwrap();
        assert_eq!(foto.ambil("a.jpg").await, Ok(None));
        for k in lain {
            assert_eq!(s3.get_bytes(k).await.unwrap(), b"lain", "{k}");
        }
    }
}
