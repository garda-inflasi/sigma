//! S3 / Cloudflare R2 / MinIO object store adapter with SHA-256 verification and atomic CAS.

use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use ml_domain::errors::DomainError;
use object_store::aws::AmazonS3Builder;
use object_store::prefix::PrefixStore;
use object_store::path::Path as ObjectPath;
use object_store::{ObjectStore, ObjectStoreExt, PutMode, PutOptions, PutPayload, UpdateVersion};
use sha2::{Digest, Sha256};

/// Compute lowercase hex SHA-256 digest of a byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Result of reading an object alongside its ETag version token for optimistic CAS updates.
#[derive(Debug, Clone)]
pub struct StoredObject {
    pub bytes: Bytes,
    pub e_tag: Option<String>,
    pub sha256: String,
}

/// Async object-store abstraction implemented for S3/R2/MinIO and in-memory test fakes.
#[async_trait]
pub trait AsyncObjectStore: Send + Sync {
    async fn put_bytes(&self, key: &str, bytes: Bytes) -> Result<String, DomainError>;
    async fn get_bytes(&self, key: &str) -> Result<StoredObject, DomainError>;
    async fn delete_key(&self, key: &str) -> Result<(), DomainError>;
    /// List object keys directly inside `prefix` (one folder level).
    async fn list_keys(&self, prefix: &str) -> Result<Vec<String>, DomainError>;
    /// Atomically replace a manifest only if its current ETag matches (prevents concurrent overwrite).
    async fn put_manifest_cas(
        &self,
        key: &str,
        bytes: Bytes,
        expected_e_tag: Option<&str>,
    ) -> Result<String, DomainError>;
}

/// Production S3-compatible store supporting Cloudflare R2 (`region = "auto"`), MinIO, and AWS S3.
#[derive(Debug, Clone)]
pub struct S3ObjectStore {
    inner: Arc<dyn ObjectStore>,
    bucket: String,
}

impl S3ObjectStore {
    pub fn build(
        endpoint: &str,
        region: &str,
        bucket: &str,
        access_key_id: &str,
        secret_access_key: &str,
        allow_http: bool,
    ) -> Result<Self, DomainError> {
        // `<bucket>/<root>`: an environment that shares the bucket works inside its own folder.
        let (name, root) = kernel::split_bucket(bucket);
        let store = AmazonS3Builder::new()
            .with_endpoint(endpoint)
            .with_region(region)
            .with_bucket_name(name)
            .with_access_key_id(access_key_id)
            .with_secret_access_key(secret_access_key)
            .with_allow_http(allow_http)
            .build()
            .map_err(|e| DomainError::Storage(format!("gagal membangun S3 client: {e}")))?;

        let inner: Arc<dyn ObjectStore> = match root {
            Some(root) => Arc::new(PrefixStore::new(store, root)),
            None => Arc::new(store),
        };
        Ok(Self {
            inner,
            bucket: bucket.to_string(),
        })
    }

    pub fn bucket(&self) -> &str {
        &self.bucket
    }

    /// Download & verify SHA-256 checksum before loading artifacts (e.g. `.safetensors` / `.usearch`).
    pub async fn get_verified(&self, key: &str, expected_sha256: &str) -> Result<Bytes, DomainError> {
        let obj = self.get_bytes(key).await?;
        if obj.sha256 != expected_sha256 {
            return Err(DomainError::ArtifactLoad(format!(
                "checksum mismatch pada '{key}': expected {expected_sha256}, got {}",
                obj.sha256
            )));
        }
        Ok(obj.bytes)
    }
}

#[async_trait]
impl AsyncObjectStore for S3ObjectStore {
    async fn put_bytes(&self, key: &str, bytes: Bytes) -> Result<String, DomainError> {
        let path = ObjectPath::from(key);
        let res = self
            .inner
            .put(&path, PutPayload::from_bytes(bytes))
            .await
            .map_err(|e| DomainError::Storage(format!("gagal upload '{key}': {e}")))?;
        Ok(res.e_tag.unwrap_or_default())
    }

    async fn get_bytes(&self, key: &str) -> Result<StoredObject, DomainError> {
        let path = ObjectPath::from(key);
        let res = self
            .inner
            .get(&path)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal download '{key}': {e}")))?;
        let e_tag = res.meta.e_tag.clone();
        let bytes = res
            .bytes()
            .await
            .map_err(|e| DomainError::Storage(format!("gagal baca body '{key}': {e}")))?;
        let sha256 = sha256_hex(&bytes);
        Ok(StoredObject {
            bytes,
            e_tag,
            sha256,
        })
    }

    async fn delete_key(&self, key: &str) -> Result<(), DomainError> {
        let path = ObjectPath::from(key);
        self.inner
            .delete(&path)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal hapus '{key}': {e}")))
    }

    async fn list_keys(&self, prefix: &str) -> Result<Vec<String>, DomainError> {
        let path = ObjectPath::from(prefix.trim_matches('/'));
        let listing = self
            .inner
            .list_with_delimiter(Some(&path))
            .await
            .map_err(|e| DomainError::Storage(format!("gagal membaca isi '{prefix}': {e}")))?;
        Ok(listing.objects.into_iter().map(|o| o.location.to_string()).collect())
    }

    async fn put_manifest_cas(
        &self,
        key: &str,
        bytes: Bytes,
        expected_e_tag: Option<&str>,
    ) -> Result<String, DomainError> {
        let path = ObjectPath::from(key);
        let mode = match expected_e_tag {
            Some(tag) => PutMode::Update(UpdateVersion {
                e_tag: Some(tag.to_string()),
                version: None,
            }),
            None => PutMode::Create,
        };
        let opts = PutOptions {
            mode,
            ..PutOptions::default()
        };
        let res = self
            .inner
            .put_opts(&path, PutPayload::from_bytes(bytes), opts)
            .await
            .map_err(|e| DomainError::Storage(format!("gagal CAS manifest '{key}': {e}")))?;
        Ok(res.e_tag.unwrap_or_default())
    }
}

/// Thread-safe in-memory object store implementing ETag CAS for deterministic tests.
#[derive(Debug, Default, Clone)]
pub struct InMemoryObjectStore {
    data: Arc<tokio::sync::RwLock<std::collections::BTreeMap<String, (Bytes, u64)>>>,
}

#[async_trait]
impl AsyncObjectStore for InMemoryObjectStore {
    async fn put_bytes(&self, key: &str, bytes: Bytes) -> Result<String, DomainError> {
        let mut map = self.data.write().await;
        let next = map.get(key).map(|(_, v)| v + 1).unwrap_or(1);
        map.insert(key.to_string(), (bytes, next));
        Ok(format!("etag-{next}"))
    }

    async fn get_bytes(&self, key: &str) -> Result<StoredObject, DomainError> {
        let map = self.data.read().await;
        let (bytes, ver) = map
            .get(key)
            .ok_or_else(|| DomainError::ArtifactLoad(format!("object tidak ditemukan: '{key}'")))?;
        Ok(StoredObject {
            bytes: bytes.clone(),
            e_tag: Some(format!("etag-{ver}")),
            sha256: sha256_hex(bytes),
        })
    }

    async fn delete_key(&self, key: &str) -> Result<(), DomainError> {
        self.data.write().await.remove(key);
        Ok(())
    }

    async fn list_keys(&self, prefix: &str) -> Result<Vec<String>, DomainError> {
        let root = format!("{}/", prefix.trim_matches('/'));
        let map = self.data.read().await;
        Ok(map
            .keys()
            .filter(|k| k.strip_prefix(&root).is_some_and(|rest| !rest.contains('/')))
            .cloned()
            .collect())
    }

    async fn put_manifest_cas(
        &self,
        key: &str,
        bytes: Bytes,
        expected_e_tag: Option<&str>,
    ) -> Result<String, DomainError> {
        let mut map = self.data.write().await;
        let current = map.get(key).map(|(_, v)| format!("etag-{v}"));
        if current.as_deref() != expected_e_tag {
            return Err(DomainError::Storage(format!(
                "konflik ETag pada '{key}': expected {expected_e_tag:?}, actual {current:?}"
            )));
        }
        let next = map.get(key).map(|(_, v)| v + 1).unwrap_or(1);
        map.insert(key.to_string(), (bytes, next));
        Ok(format!("etag-{next}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn in_memory_store_enforces_etag_cas_optimistic_lock() {
        let store = InMemoryObjectStore::default();
        let tag1 = store
            .put_manifest_cas("models/manifests/active.json", Bytes::from_static(b"{\"v\":1}"), None)
            .await
            .expect("initial create");
        // Creating again must fail.
        assert!(
            store
                .put_manifest_cas("models/manifests/active.json", Bytes::from_static(b"{\"v\":2}"), None)
                .await
                .is_err()
        );
        // Wrong ETag must fail.
        assert!(
            store
                .put_manifest_cas(
                    "models/manifests/active.json",
                    Bytes::from_static(b"{\"v\":2}"),
                    Some("etag-999"),
                )
                .await
                .is_err()
        );
        // Matching ETag succeeds.
        let tag2 = store
            .put_manifest_cas(
                "models/manifests/active.json",
                Bytes::from_static(b"{\"v\":2}"),
                Some(&tag1),
            )
            .await
            .expect("cas update");
        assert_ne!(tag1, tag2);
    }
}
