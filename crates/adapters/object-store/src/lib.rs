//! S3 / Cloudflare R2 object-store adapter for ML serving manifests & Parquet archive reads.

pub mod foto;
pub mod raw_preview;

use std::sync::Arc;

use arrow_array::RecordBatchReader;
use kernel::{KernelError, S3Env, SecretString, split_bucket};
use object_store::{ObjectStore, ObjectStoreExt};
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjPath;
use object_store::prefix::PrefixStore;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct ObjectStoreConfig {
    pub endpoint: String,
    pub region: String,
    /// Bucket, or `<bucket>/<root>` (see `kernel::split_bucket`).
    pub bucket: String,
    pub access_key_id: SecretString,
    pub secret_access_key: SecretString,
}

#[derive(Clone)]
pub struct S3ArchiveReader {
    store: Arc<dyn ObjectStore>,
    bucket: String,
    folder_foto: foto::FolderFoto,
}

impl std::fmt::Debug for S3ArchiveReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("S3ArchiveReader")
            .field("bucket", &self.bucket)
            .finish()
    }
}

impl S3ArchiveReader {
    pub fn from_config(cfg: &ObjectStoreConfig) -> Result<Self, KernelError> {
        let (bucket, root) = split_bucket(&cfg.bucket);
        let store = AmazonS3Builder::new()
            .with_endpoint(&cfg.endpoint)
            .with_region(&cfg.region)
            .with_bucket_name(bucket)
            .with_access_key_id(cfg.access_key_id.expose())
            .with_secret_access_key(cfg.secret_access_key.expose())
            .with_allow_http(cfg.endpoint.starts_with("http://"))
            .build()
            .map_err(|e| KernelError::Internal(format!("gagal init S3 object store: {e}")))?;

        let store: Arc<dyn ObjectStore> = match root {
            Some(root) => Arc::new(PrefixStore::new(store, root)),
            None => Arc::new(store),
        };
        Ok(Self {
            store,
            bucket: cfg.bucket.clone(),
            folder_foto: foto::FolderFoto::default(),
        })
    }

    /// Reader for the bucket of the active environment; `None` when object storage is not configured.
    pub fn from_env() -> Result<Option<Self>, KernelError> {
        let env = S3Env::from_process_env()?;
        if !env.is_configured() {
            return Ok(None);
        }
        let folder = foto::FolderFoto::baca(std::env::var("S3_PREFIX_LAPANGAN").ok().as_deref())?;
        Self::from_config(&ObjectStoreConfig {
            endpoint: env.endpoint,
            region: env.region,
            bucket: env.bucket,
            access_key_id: env.access_key_id,
            secret_access_key: env.secret_access_key,
        })
        .map(|s3| Some(s3.dengan_folder_foto(folder)))
    }

    /// Reader over any object store, e.g. `object_store::memory::InMemory` in tests and local tools.
    pub fn with_store(store: Arc<dyn ObjectStore>, bucket: impl Into<String>) -> Self {
        Self {
            store,
            bucket: bucket.into(),
            folder_foto: foto::FolderFoto::default(),
        }
    }

    /// Same bucket, with the photo evidence in `folder`.
    #[must_use]
    pub fn dengan_folder_foto(self, folder: foto::FolderFoto) -> Self {
        Self { folder_foto: folder, ..self }
    }

    pub fn folder_foto(&self) -> &foto::FolderFoto {
        &self.folder_foto
    }

    /// Reader over an empty in-memory store, for tests of code that only holds an `S3ArchiveReader`.
    pub fn in_memory(bucket: impl Into<String>) -> Self {
        Self::with_store(Arc::new(object_store::memory::InMemory::new()), bucket)
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// Size of one object. A missing object is `NotFound` without the key, so it can be shown to a user.
    pub async fn head_size(&self, key: &str) -> Result<u64, KernelError> {
        let meta = self
            .store
            .head(&ObjPath::from(key))
            .await
            .map_err(|e| object_error("head", key, e))?;
        Ok(meta.size)
    }

    /// Whole object when it is at most `max_bytes`; a larger one is refused before it is downloaded.
    pub async fn get_bytes_bounded(&self, key: &str, max_bytes: u64) -> Result<bytes::Bytes, KernelError> {
        let size = self.head_size(key).await?;
        if size > max_bytes {
            return Err(KernelError::Conflict(format!(
                "Berkas terlalu besar untuk dipratinjau ({}, batas {})",
                ukuran(size),
                ukuran(max_bytes)
            )));
        }
        if size == 0 {
            return Ok(bytes::Bytes::new());
        }
        self.store
            .get_range(&ObjPath::from(key), 0..size)
            .await
            .map_err(|e| object_error("get_range", key, e))
    }

    pub async fn read_manifest_json(&self, key: &str) -> Result<Value, KernelError> {
        let bytes = self.get_bytes(key).await?;
        serde_json::from_slice(&bytes)
            .map_err(|e| KernelError::Validation(format!("manifest JSON tidak valid: {e}")))
    }

    pub async fn get_bytes(&self, key: &str) -> Result<Vec<u8>, KernelError> {
        let path = ObjPath::from(key);
        let bytes = self
            .store
            .get(&path)
            .await
            .map_err(|e| KernelError::NotFound(format!("objek S3 '{key}' tidak terbaca: {e}")))?
            .bytes()
            .await
            .map_err(|e| KernelError::Internal(format!("baca bytes S3 gagal: {e}")))?;
        Ok(bytes.to_vec())
    }

    pub async fn put_bytes(&self, key: &str, data: Vec<u8>) -> Result<(), KernelError> {
        let path = ObjPath::from(key);
        self.store
            .put(&path, data.into())
            .await
            .map_err(|e| KernelError::Internal(format!("upload objek S3 '{key}' gagal: {e}")))?;
        Ok(())
    }

    pub async fn delete_object(&self, key: &str) -> Result<(), KernelError> {
        let path = ObjPath::from(key);
        self.store
            .delete(&path)
            .await
            .map_err(|e| KernelError::Internal(format!("hapus objek S3 '{key}' gagal: {e}")))?;
        Ok(())
    }

    /// Read cold-archive Parquet rows (> 90 days) from S3/R2 into JSON metadata summary + row sample.
    pub async fn read_parquet_archive_summary(
        &self,
        key: &str,
        max_rows: usize,
    ) -> Result<Value, KernelError> {
        let raw = self.get_bytes(key).await?;
        let reader =
            parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::from(raw))
                .map_err(|e| KernelError::Validation(format!("berkas Parquet tidak valid: {e}")))?
                .with_batch_size(max_rows.clamp(1, 500))
                .build()
                .map_err(|e| KernelError::Internal(format!("gagal buka Parquet reader: {e}")))?;

        let schema_fields: Vec<String> = reader
            .schema()
            .fields()
            .iter()
            .map(|f| f.name().clone())
            .collect();
        let mut total_rows = 0usize;
        for batch in reader {
            let b = batch.map_err(|e| KernelError::Internal(format!("baca batch Parquet gagal: {e}")))?;
            total_rows += b.num_rows();
            if total_rows >= max_rows {
                break;
            }
        }
        Ok(serde_json::json!({
            "key": key,
            "columns": schema_fields,
            "rows_read": total_rows,
        }))
    }
}

/// `NotFound` with a fixed message for a missing object; any other failure stays internal (logged, never shown).
fn object_error(op: &str, key: &str, e: object_store::Error) -> KernelError {
    match e {
        object_store::Error::NotFound { .. } => {
            KernelError::NotFound("Berkas tidak ditemukan di object storage".into())
        }
        other => KernelError::Internal(format!("{op} objek S3 '{key}' gagal: {other}")),
    }
}

/// Human size of a byte count (`1.5 MiB`).
fn ukuran(n: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    match n {
        n if n >= MIB => format!("{:.1} MiB", n as f64 / MIB as f64),
        n if n >= KIB => format!("{:.1} KiB", n as f64 / KIB as f64),
        n => format!("{n} byte"),
    }
}
