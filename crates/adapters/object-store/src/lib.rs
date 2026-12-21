//! S3 / Cloudflare R2 object-store adapter for ML serving manifests & Parquet archive reads.

use std::sync::Arc;

use arrow_array::RecordBatchReader;
use kernel::{KernelError, S3Env, SecretString};
use object_store::aws::AmazonS3Builder;
use object_store::path::Path as ObjPath;
use object_store::ObjectStore;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct ObjectStoreConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key_id: SecretString,
    pub secret_access_key: SecretString,
}

#[derive(Clone)]
pub struct S3ArchiveReader {
    store: Arc<dyn ObjectStore>,
    bucket: String,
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
        let store = AmazonS3Builder::new()
            .with_endpoint(&cfg.endpoint)
            .with_region(&cfg.region)
            .with_bucket_name(&cfg.bucket)
            .with_access_key_id(cfg.access_key_id.expose())
            .with_secret_access_key(cfg.secret_access_key.expose())
            .with_allow_http(cfg.endpoint.starts_with("http://"))
            .build()
            .map_err(|e| KernelError::Internal(format!("gagal init S3 object store: {e}")))?;

        Ok(Self {
            store: Arc::new(store),
            bucket: cfg.bucket.clone(),
        })
    }

    /// Reader for the bucket of the active environment; `None` when object storage is not configured.
    pub fn from_env() -> Result<Option<Self>, KernelError> {
        let env = S3Env::from_process_env()?;
        if !env.is_configured() {
            return Ok(None);
        }
        Self::from_config(&ObjectStoreConfig {
            endpoint: env.endpoint,
            region: env.region,
            bucket: env.bucket,
            access_key_id: env.access_key_id,
            secret_access_key: env.secret_access_key,
        })
        .map(Some)
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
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
        let reader = parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder::try_new(
            bytes::Bytes::from(raw),
        )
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
