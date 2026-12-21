//! Append-only `f16` `.safetensors` embedding shards, compact RAM metadata filters, and cosine search.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use half::f16;
use ml_domain::errors::DomainError;
use safetensors::tensor::{Dtype, SafeTensors, TensorView};
use serde::{Deserialize, Serialize};

/// Compact filter metadata kept in RAM (~10–20 MB for 500k entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryMetadata {
    pub id: String,
    pub source_type: String,
    pub wilayah_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub timestamp_epoch: i64,
    pub text: String,
}

/// Optional pre-filter applied before scoring embedding vectors.
#[derive(Debug, Clone, Default)]
pub struct MemoryFilter<'a> {
    pub source_type: Option<&'a str>,
    pub wilayah_kode: Option<&'a str>,
    pub komoditas_kode: Option<&'a str>,
    pub since_epoch: Option<i64>,
}

impl MemoryFilter<'_> {
    pub fn matches(&self, meta: &MemoryMetadata) -> bool {
        if let Some(st) = self.source_type
            && meta.source_type != st
        {
            return false;
        }
        if let Some(w) = self.wilayah_kode
            && meta.wilayah_kode.as_deref() != Some(w)
        {
            return false;
        }
        if let Some(k) = self.komoditas_kode
            && meta.komoditas_kode.as_deref() != Some(k)
        {
            return false;
        }
        if let Some(ts) = self.since_epoch
            && meta.timestamp_epoch < ts
        {
            return false;
        }
        true
    }
}

/// Scored retrieval hit returned to `apiv2` / LLM tool-use layer.
#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    pub id: String,
    pub score: f32,
    pub metadata: MemoryMetadata,
}

/// Manifest stored at `memory/manifest.json` referencing immutable shards & optional `.usearch` index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryManifest {
    pub version: String,
    pub dim: usize,
    pub embedding_model: String,
    pub updated_at: DateTime<Utc>,
    pub shards: Vec<MemoryShardRef>,
    pub ann_index_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryShardRef {
    pub shard_prefix: String,
    pub row_count: usize,
    pub embeddings_sha256: String,
    pub metadata_sha256: String,
}

/// Encode `Vec<Vec<f32>>` row-major embeddings into `float16` `.safetensors` bytes (50% size reduction).
pub fn encode_embeddings_f16_safetensors(vectors: &[Vec<f32>], dim: usize) -> Result<Vec<u8>, DomainError> {
    let mut raw = Vec::with_capacity(vectors.len() * dim * 2);
    for v in vectors {
        if v.len() != dim {
            return Err(DomainError::InvalidPayload(format!(
                "dimensi embedding tidak cocok: expected {dim}, got {}",
                v.len()
            )));
        }
        for &x in v {
            raw.extend_from_slice(&f16::from_f32(x).to_le_bytes());
        }
    }
    let view = TensorView::new(Dtype::F16, vec![vectors.len(), dim], &raw)
        .map_err(|e| DomainError::Storage(format!("tensor embeddings gagal: {e}")))?;
    let mut map = HashMap::new();
    map.insert("embeddings".to_string(), view);
    safetensors::serialize(&map, &None)
        .map_err(|e| DomainError::Storage(format!("gagal serialize embeddings.safetensors: {e}")))
}

/// Decode `float16` `.safetensors` bytes into flat `Vec<f16>` + `(rows, dim)` shape.
pub fn decode_embeddings_f16_safetensors(bytes: &[u8]) -> Result<(Vec<f16>, usize, usize), DomainError> {
    let st = SafeTensors::deserialize(bytes)
        .map_err(|e| DomainError::ArtifactLoad(format!("gagal baca embeddings.safetensors: {e}")))?;
    let view = st
        .tensor("embeddings")
        .map_err(|e| DomainError::ArtifactLoad(format!("tensor 'embeddings' tidak ada: {e}")))?;
    let shape = view.shape();
    if shape.len() != 2 {
        return Err(DomainError::ArtifactLoad("shape embeddings harus 2D [N, D]".into()));
    }
    let (rows, dim) = (shape[0], shape[1]);
    let data = view.data();
    if data.len() != rows * dim * 2 {
        return Err(DomainError::ArtifactLoad("panjang byte embeddings F16 tidak sesuai shape".into()));
    }
    let vals = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| f16::from_le_bytes(b))
        .collect();
    Ok((vals, rows, dim))
}

/// In-memory / mmap-backed RAG memory shard collection supporting incremental append & filtered search.
#[derive(Debug, Clone)]
pub struct LocalMemoryStore {
    dim: usize,
    vectors: Vec<f16>,
    metadata: Vec<MemoryMetadata>,
}

impl LocalMemoryStore {
    pub fn new(dim: usize) -> Self {
        Self {
            dim,
            vectors: Vec::new(),
            metadata: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.metadata.len()
    }

    pub fn is_empty(&self) -> bool {
        self.metadata.is_empty()
    }

    /// Incrementally insert newly embedded documents without re-indexing old entries.
    pub fn append(&mut self, embedding: &[f32], meta: MemoryMetadata) -> Result<(), DomainError> {
        if embedding.len() != self.dim {
            return Err(DomainError::InvalidPayload(format!(
                "dimensi tidak cocok: expected {}, got {}",
                self.dim,
                embedding.len()
            )));
        }
        self.vectors.extend(embedding.iter().map(|&x| f16::from_f32(x)));
        self.metadata.push(meta);
        Ok(())
    }

    /// Pre-filtered cosine similarity top-k search (exact for local cache; swap to `.usearch` HNSW at 500k+).
    pub fn search(&self, query: &[f32], filter: &MemoryFilter<'_>, top_k: usize) -> Result<Vec<SearchHit>, DomainError> {
        if query.len() != self.dim {
            return Err(DomainError::InvalidPayload("dimensi query tidak cocok".into()));
        }
        let q_norm = query.iter().map(|x| x * x).sum::<f32>().sqrt();
        if q_norm <= 1e-12 || top_k == 0 {
            return Ok(Vec::new());
        }

        let mut scored: Vec<(f32, usize)> = Vec::new();
        for (i, meta) in self.metadata.iter().enumerate() {
            if !filter.matches(meta) {
                continue;
            }
            let slice = &self.vectors[i * self.dim..(i + 1) * self.dim];
            let mut dot = 0.0_f32;
            let mut v_norm_sq = 0.0_f32;
            for (&q, &v_h) in query.iter().zip(slice.iter()) {
                let v = v_h.to_f32();
                dot += q * v;
                v_norm_sq += v * v;
            }
            let denom = q_norm * v_norm_sq.sqrt();
            if denom > 1e-12 {
                scored.push((dot / denom, i));
            }
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.truncate(top_k);

        Ok(scored
            .into_iter()
            .map(|(score, i)| SearchHit {
                id: self.metadata[i].id.clone(),
                score,
                metadata: self.metadata[i].clone(),
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_safetensors_roundtrips_and_filtered_cosine_search_ranks_best_hit() {
        let vecs = vec![vec![1.0, 0.0, 0.0, 0.0], vec![0.0, 1.0, 0.0, 0.0]];
        let bytes = encode_embeddings_f16_safetensors(&vecs, 4).expect("encode");
        // F16: 2 * 4 * 2 = 16 bytes tensor payload (+ tiny JSON header)
        let (decoded, rows, dim) = decode_embeddings_f16_safetensors(&bytes).expect("decode");
        assert_eq!((rows, dim, decoded.len()), (2, 4, 8));

        let mut store = LocalMemoryStore::new(4);
        store
            .append(
                &[0.9, 0.1, 0.0, 0.0],
                MemoryMetadata {
                    id: "brief-1171".into(),
                    source_type: "policy_brief".into(),
                    wilayah_kode: Some("1171".into()),
                    komoditas_kode: Some("CBM-KRT".into()),
                    timestamp_epoch: 100,
                    text: "Operasi pasar cabai di Banda Aceh berhasil menurunkan harga".into(),
                },
            )
            .unwrap();
        store
            .append(
                &[0.95, 0.05, 0.0, 0.0],
                MemoryMetadata {
                    id: "brief-1174".into(),
                    source_type: "policy_brief".into(),
                    wilayah_kode: Some("1174".into()),
                    komoditas_kode: Some("CBM-KRT".into()),
                    timestamp_epoch: 100,
                    text: "Intervensi cabai di Lhokseumawe".into(),
                },
            )
            .unwrap();

        let filter = MemoryFilter {
            wilayah_kode: Some("1171"),
            ..Default::default()
        };
        let hits = store.search(&[1.0, 0.0, 0.0, 0.0], &filter, 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "brief-1171");
        assert!(hits[0].score > 0.99);
    }
}
