//! Append-only Zone 1 ZSTD Parquet + SHA-256 manifest writer.
//!
//! Uses `infra-clients[object-storage]` (`S3ArchiveReader`) for S3/R2 uploads, with
//! an isolated local directory fallback for unit/shadow tests.
//! Enforces immutability (never silently overwrites an existing `run_id` Parquet object).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use crawler_core::domain::{CrawlerError, DataPoint, ParquetWriteResult};
use crawler_core::schema::{
    build_manifest, build_manifest_key, build_raw_parquet_key, encode_parquet_zstd,
    serialize_points_to_raw_rows, sha256_hex,
};
use object_store_adapter::{ObjectStoreConfig, S3ArchiveReader};

use crate::config::CrawlerConfig;

#[derive(Clone)]
pub struct Zone1ParquetWriter {
    s3: Option<S3ArchiveReader>,
    bucket: String,
    raw_prefix: String,
    local_dir: Option<PathBuf>,
}

impl std::fmt::Debug for Zone1ParquetWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Zone1ParquetWriter")
            .field("has_s3", &self.s3.is_some())
            .field("bucket", &self.bucket)
            .field("raw_prefix", &self.raw_prefix)
            .field("local_dir", &self.local_dir)
            .finish()
    }
}

impl Zone1ParquetWriter {
    pub fn from_config(cfg: &CrawlerConfig) -> Result<Self, CrawlerError> {
        let s3 = if cfg.has_s3() {
            let endpoint = cfg.s3_endpoint.clone().unwrap_or_default();
            let access_key_id = cfg
                .s3_access_key_id
                .clone()
                .ok_or_else(|| CrawlerError::Config("S3_ACCESS_KEY_ID wajib diisi".into()))?;
            let secret_access_key = cfg
                .s3_secret_access_key
                .clone()
                .ok_or_else(|| CrawlerError::Config("S3_SECRET_ACCESS_KEY wajib diisi".into()))?;
            Some(
                S3ArchiveReader::from_config(&ObjectStoreConfig {
                    endpoint,
                    region: cfg.s3_region.clone(),
                    bucket: cfg.s3_bucket.clone(),
                    access_key_id,
                    secret_access_key,
                })
                .map_err(|e| CrawlerError::Config(format!("gagal init S3: {e}")))?,
            )
        } else {
            None
        };
        Ok(Self {
            s3,
            bucket: cfg.s3_bucket.clone(),
            raw_prefix: cfg.s3_raw_prefix.clone(),
            local_dir: cfg.local_raw_dir.clone(),
        })
    }

    pub fn local_only(dir: impl Into<PathBuf>, bucket: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            s3: None,
            bucket: bucket.into(),
            raw_prefix: prefix.into(),
            local_dir: Some(dir.into()),
        }
    }

    /// Start of every stored path: `s3://<bucket>/`, or the local folder.
    pub fn storage_root(&self) -> String {
        if self.s3.is_some() {
            return format!("s3://{}/", self.bucket);
        }
        let base = self.local_dir.as_deref().unwrap_or_else(|| Path::new("."));
        format!("{}/", base.display())
    }

    pub fn has_backend(&self) -> bool {
        self.s3.is_some() || self.local_dir.is_some()
    }

    pub fn has_s3(&self) -> bool {
        self.s3.is_some()
    }

    async fn put_immutable(&self, key: &str, data: Vec<u8>) -> Result<String, CrawlerError> {
        if let Some(s3) = &self.s3 {
            s3.put_bytes(key, data)
                .await
                .map_err(|e| CrawlerError::Serialization(format!("upload S3 '{key}' gagal: {e}")))?;
            return Ok(format!("s3://{}/{key}", self.bucket));
        }
        let Some(base) = &self.local_dir else {
            return Err(CrawlerError::Config(
                "tidak ada backend S3 maupun DATA_RAW_DIR untuk menulis Parquet".into(),
            ));
        };
        let dest = base.join(key);
        if dest.exists() {
            return Err(CrawlerError::Serialization(format!(
                "immutable append-only menolak overwrite: {}",
                dest.display()
            )));
        }
        if let Some(parent) = dest.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| CrawlerError::Serialization(format!("mkdir gagal: {e}")))?;
        }
        tokio::fs::write(&dest, data)
            .await
            .map_err(|e| CrawlerError::Serialization(format!("tulis file gagal: {e}")))?;
        Ok(dest.display().to_string())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn write_run(
        &self,
        run_id: &str,
        source_code: &str,
        dataset_name: &str,
        crawl_date: &str,
        written_at: DateTime<Utc>,
        points: &[DataPoint],
        is_backfill: bool,
    ) -> Result<ParquetWriteResult, CrawlerError> {
        let rows = serialize_points_to_raw_rows(points, written_at, crawl_date, run_id, is_backfill)?;
        let parquet_bytes = encode_parquet_zstd(&rows)?;
        let sha256 = sha256_hex(&parquet_bytes);
        let byte_size = parquet_bytes.len();
        let last_available_date = points.iter().map(|p| p.period).max();

        let parquet_key =
            build_raw_parquet_key(&self.raw_prefix, source_code, dataset_name, crawl_date, run_id);
        let manifest_key = build_manifest_key(&self.raw_prefix, run_id);
        let dir_part = parquet_key
            .rsplit_once('/')
            .map(|(d, _)| d)
            .unwrap_or(&parquet_key);
        let s3_prefix = format!("{}{dir_part}/", self.storage_root());

        self.put_immutable(&parquet_key, parquet_bytes).await?;

        let manifest = build_manifest(
            run_id,
            source_code,
            dataset_name,
            crawl_date,
            &parquet_key,
            rows.len(),
            byte_size,
            &sha256,
            last_available_date,
            written_at,
        );
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| CrawlerError::Serialization(format!("serialisasi manifest gagal: {e}")))?;
        self.put_immutable(&manifest_key, manifest_bytes).await?;

        Ok(ParquetWriteResult {
            run_id: run_id.to_string(),
            s3_prefix,
            parquet_key,
            manifest_key,
            payload_sha256: sha256,
            row_count: rows.len(),
            last_available_date,
            byte_size,
        })
    }

    pub async fn read_bytes(&self, key: &str) -> Result<Vec<u8>, CrawlerError> {
        if let Some(s3) = &self.s3 {
            return s3
                .get_bytes(key)
                .await
                .map_err(|e| CrawlerError::Serialization(format!("baca S3 '{key}' gagal: {e}")));
        }
        let Some(base) = &self.local_dir else {
            return Err(CrawlerError::Config("tidak ada backend storage".into()));
        };
        tokio::fs::read(base.join(key))
            .await
            .map_err(|e| CrawlerError::Serialization(format!("baca file lokal gagal: {e}")))
    }

    pub async fn delete_key(&self, key: &str) -> Result<(), CrawlerError> {
        if let Some(s3) = &self.s3 {
            return s3
                .delete_object(key)
                .await
                .map_err(|e| CrawlerError::Serialization(format!("hapus S3 '{key}' gagal: {e}")));
        }
        if let Some(base) = &self.local_dir {
            let p = base.join(key);
            if p.exists() {
                tokio::fs::remove_file(p)
                    .await
                    .map_err(|e| CrawlerError::Serialization(format!("hapus file lokal gagal: {e}")))?;
            }
        }
        Ok(())
    }
}
