//! Native C++ `usearch` HNSW backend (`.usearch`, `f16`/`i8`, zero-copy `mmap`) behind
//! `--features usearch` for 500k+ S3-native RAG vector search (`28.3`, `28.6`).
//!
//! Zero `pgvector`, zero MongoDB, zero external vector database daemon.

use std::path::Path;

use ml_domain::errors::DomainError;
use usearch::{Index, IndexOptions, MetricKind, ScalarKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum USearchQuant {
    F16,
    I8,
}

impl USearchQuant {
    fn to_scalar(self) -> ScalarKind {
        match self {
            Self::F16 => ScalarKind::F16,
            Self::I8 => ScalarKind::I8,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::F16 => "f16",
            Self::I8 => "i8",
        }
    }
}

/// Wrapper over native `usearch::Index` supporting incremental `add`, `.usearch` persistence,
/// zero-copy `mmap` (`view_mmap`), and predicate-filtered cosine search.
pub struct USearchIndex {
    inner: Index,
    pub dim: usize,
    pub quantization: USearchQuant,
}

impl std::fmt::Debug for USearchIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("USearchIndex")
            .field("dim", &self.dim)
            .field("quantization", &self.quantization)
            .field("size", &self.inner.size())
            .finish()
    }
}

impl USearchIndex {
    pub fn new(
        dim: usize,
        quantization: USearchQuant,
        connectivity: usize,
        expansion_add: usize,
        expansion_search: usize,
    ) -> Result<Self, DomainError> {
        let opts = IndexOptions {
            dimensions: dim,
            metric: MetricKind::Cos,
            quantization: quantization.to_scalar(),
            connectivity,
            expansion_add,
            expansion_search,
            multi: false,
        };
        let inner = Index::new(&opts)
            .map_err(|e| DomainError::Storage(format!("usearch init failed: {e}")))?;
        Ok(Self {
            inner,
            dim,
            quantization,
        })
    }

    pub fn reserve(&self, capacity: usize) -> Result<(), DomainError> {
        self.inner
            .reserve(capacity)
            .map_err(|e| DomainError::Storage(format!("usearch reserve failed: {e}")))
    }

    pub fn add(&self, key: u64, vector: &[f32]) -> Result<(), DomainError> {
        if vector.len() != self.dim {
            return Err(DomainError::InvalidPayload(format!(
                "vector dim mismatch: expected {}, got {}",
                self.dim,
                vector.len()
            )));
        }
        self.inner
            .add(key, vector)
            .map_err(|e| DomainError::Storage(format!("usearch add failed: {e}")))
    }

    pub fn save(&self, path: &Path) -> Result<(), DomainError> {
        let p = path
            .to_str()
            .ok_or_else(|| DomainError::InvalidPayload("invalid UTF-8 path for .usearch".into()))?;
        self.inner
            .save(p)
            .map_err(|e| DomainError::Storage(format!("usearch save failed: {e}")))
    }

    /// Open an immutable `.usearch` artifact using zero-copy OS `mmap` (`Index::view`).
    pub fn view_mmap(
        path: &Path,
        dim: usize,
        quantization: USearchQuant,
        expansion_search: usize,
    ) -> Result<Self, DomainError> {
        let idx = Self::new(dim, quantization, 16, 128, expansion_search)?;
        let p = path
            .to_str()
            .ok_or_else(|| DomainError::InvalidPayload("invalid UTF-8 path for .usearch".into()))?;
        idx.inner
            .view(p)
            .map_err(|e| DomainError::ArtifactLoad(format!("usearch mmap view failed: {e}")))?;
        Ok(idx)
    }

    pub fn size(&self) -> usize {
        self.inner.size()
    }

    /// Return `(key, cosine_similarity)` ordered best-first.
    pub fn search(&self, query: &[f32], k: usize) -> Result<Vec<(u64, f32)>, DomainError> {
        let matches = self
            .inner
            .search(query, k)
            .map_err(|e| DomainError::Storage(format!("usearch search failed: {e}")))?;
        Ok(matches
            .keys
            .into_iter()
            .zip(matches.distances)
            .map(|(key, dist)| (key, 1.0 - dist))
            .collect())
    }

    /// Predicate-filtered cosine ANN search (compatible with compact RAM metadata arrays).
    pub fn search_filtered<F>(
        &self,
        query: &[f32],
        k: usize,
        predicate: F,
    ) -> Result<Vec<(u64, f32)>, DomainError>
    where
        F: Fn(u64) -> bool,
    {
        let matches = self
            .inner
            .filtered_search(query, k, predicate)
            .map_err(|e| DomainError::Storage(format!("usearch filtered_search failed: {e}")))?;
        Ok(matches
            .keys
            .into_iter()
            .zip(matches.distances)
            .map(|(key, dist)| (key, 1.0 - dist))
            .collect())
    }
    /// Safe pre-filtered cosine ANN search that short-circuits immediately (`< 1 us`) when the
    /// compact RAM metadata filter matches zero rows — avoiding USearch's exhaustive graph scan
    /// (~183 ms on 500k vectors when 0 candidates exist).
    pub fn search_with_prefilter<F>(
        &self,
        query: &[f32],
        k: usize,
        matched_count: usize,
        predicate: F,
    ) -> Result<Vec<(u64, f32)>, DomainError>
    where
        F: Fn(u64) -> bool,
    {
        if matched_count == 0 || k == 0 {
            return Ok(Vec::new());
        }
        self.search_filtered(query, k.min(matched_count), predicate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usearch_add_save_mmap_and_filtered_search() {
        let dim = 16usize;
        let idx = USearchIndex::new(dim, USearchQuant::F16, 16, 64, 64).unwrap();
        idx.reserve(64).unwrap();
        for i in 0..32u64 {
            let mut v = vec![0.0f32; dim];
            v[(i as usize) % dim] = 1.0;
            v[((i as usize) * 3 + 1) % dim] += 0.25;
            idx.add(i, &v).unwrap();
        }
        assert_eq!(idx.size(), 32);

        let tmp = std::env::temp_dir().join(format!("garda_usearch_test_{}.usearch", std::process::id()));
        idx.save(&tmp).unwrap();

        let viewed = USearchIndex::view_mmap(&tmp, dim, USearchQuant::F16, 64).unwrap();
        assert_eq!(viewed.size(), 32);

        let mut q = vec![0.0f32; dim];
        q[0] = 1.0;
        q[1] = 0.25;
        let hits = viewed.search(&q, 3).unwrap();
        assert!(!hits.is_empty());
        assert!(hits[0].1 > 0.99);

        let filtered = viewed.search_filtered(&q, 3, |k| k % 2 == 1).unwrap();
        assert!(filtered.iter().all(|(k, _)| k % 2 == 1));

        // Zero-match prefilter short-circuits in sub-millisecond time without graph traversal.
        let t0 = std::time::Instant::now();
        let empty = viewed.search_with_prefilter(&q, 5, 0, |_| false).unwrap();
        assert!(empty.is_empty());
        assert!(t0.elapsed() < std::time::Duration::from_millis(1));

        let pre_ok = viewed.search_with_prefilter(&q, 3, 16, |k| k % 2 == 0).unwrap();
        assert!(!pre_ok.is_empty());
        assert!(pre_ok.iter().all(|(k, _)| k % 2 == 0));

        let _ = std::fs::remove_file(&tmp);
    }
}
