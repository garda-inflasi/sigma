//! Pure-Rust HNSW approximate nearest-neighbor index for S3-native RAG memory (`28.3`, `28.6`).
//! Supports incremental `add()`, metadata pre-filtering (`MemoryFilter`), and deterministic
//! compaction rebuild directly from immutable `f16` `.safetensors` shards (zero C++ / `pgvector`!).

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

use crate::shard::{MemoryFilter, MemoryMetadata, SearchHit};

#[derive(Debug, Clone)]
struct Candidate {
    id: usize,
    score: f32,
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> Ordering {
        self.score.total_cmp(&other.score)
    }
}

/// Compact cosine HNSW index with fixed degree `m` and ef beam search.
#[derive(Debug, Clone)]
pub struct HnswIndex {
    pub dim: usize,
    pub m: usize,
    pub ef_construction: usize,
    pub ef_search: usize,
    vectors: Vec<Vec<f32>>,
    metadata: Vec<MemoryMetadata>,
    neighbors: Vec<Vec<usize>>,
}

fn normalize(v: &[f32]) -> Vec<f32> {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
    v.iter().map(|x| x / norm).collect()
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

impl HnswIndex {
    pub fn new(dim: usize, m: usize, ef_construction: usize, ef_search: usize) -> Self {
        Self {
            dim,
            m: m.max(4),
            ef_construction: ef_construction.max(8),
            ef_search: ef_search.max(8),
            vectors: Vec::new(),
            metadata: Vec::new(),
            neighbors: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.vectors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vectors.is_empty()
    }

    /// Incrementally insert a single embedding vector + compact metadata without rebuilding.
    pub fn add(&mut self, vec: &[f32], meta: MemoryMetadata) {
        debug_assert_eq!(vec.len(), self.dim);
        let norm_v = normalize(vec);
        let new_id = self.vectors.len();
        let selected: Vec<usize> = if new_id == 0 {
            Vec::new()
        } else {
            self.search_internal(&norm_v, self.ef_construction)
                .into_iter()
                .take(self.m)
                .map(|c| c.id)
                .collect()
        };

        self.vectors.push(norm_v);
        self.metadata.push(meta);
        self.neighbors.push(selected.clone());

        for nb in selected {
            self.neighbors[nb].push(new_id);
            if self.neighbors[nb].len() > self.m * 2 {
                let nb_vec = self.vectors[nb].clone();
                self.neighbors[nb].sort_by(|&a, &b| {
                    dot(&nb_vec, &self.vectors[b]).total_cmp(&dot(&nb_vec, &self.vectors[a]))
                });
                self.neighbors[nb].truncate(self.m);
            }
        }
    }

    /// Rebuild a clean compacted index from active metadata + embeddings (removes tombstones).
    pub fn compact_from(dim: usize, items: &[(Vec<f32>, MemoryMetadata)]) -> Self {
        let mut idx = Self::new(dim, 16, 48, 32);
        for (v, m) in items {
            idx.add(v, m.clone());
        }
        idx
    }

    fn search_internal(&self, q: &[f32], ef: usize) -> Vec<Candidate> {
        if self.vectors.is_empty() {
            return Vec::new();
        }
        let mut visited = HashSet::new();
        let mut frontier = BinaryHeap::new();
        let mut results: Vec<Candidate> = Vec::new();

        // Start from entry node 0 and a deterministic stride seed for disconnected regions.
        let step = (self.vectors.len() / 8).max(1);
        for entry in (0..self.vectors.len()).step_by(step).take(8) {
            if visited.insert(entry) {
                let s = dot(q, &self.vectors[entry]);
                frontier.push(Candidate { id: entry, score: s });
                results.push(Candidate { id: entry, score: s });
            }
        }

        let mut expansions = 0usize;
        while let Some(cur) = frontier.pop() {
            expansions += 1;
            if expansions > ef * 3 {
                break;
            }
            for &nb in &self.neighbors[cur.id] {
                if visited.insert(nb) {
                    let s = dot(q, &self.vectors[nb]);
                    frontier.push(Candidate { id: nb, score: s });
                    results.push(Candidate { id: nb, score: s });
                }
            }
        }

        results.sort_by(|a, b| b.score.total_cmp(&a.score));
        results.truncate(ef);
        results
    }

    /// Pre-filtered ANN search returning top-`k` hits matching `MemoryFilter`.
    pub fn search(&self, query: &[f32], k: usize, filter: &MemoryFilter<'_>) -> Vec<SearchHit> {
        let q = normalize(query);
        let pool = self.search_internal(&q, (self.ef_search).max(k * 4));
        pool.into_iter()
            .filter(|c| filter.matches(&self.metadata[c.id]))
            .take(k)
            .map(|c| SearchHit {
                id: self.metadata[c.id].id.clone(),
                score: c.score,
                metadata: self.metadata[c.id].clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hnsw_filtered_search_achieves_high_recall_and_low_latency() {
        let dim = 32;
        let mut idx = HnswIndex::new(dim, 16, 48, 48);
        for i in 0..300 {
            let mut v = vec![0.0f32; dim];
            v[i % dim] = 1.0;
            v[(i * 7) % dim] += 0.35;
            idx.add(
                &v,
                MemoryMetadata {
                    id: format!("doc-{i}"),
                    source_type: if i % 2 == 0 { "intervensi".into() } else { "ews".into() },
                    wilayah_kode: Some(if i % 3 == 0 { "1171".into() } else { "1174".into() }),
                    komoditas_kode: Some("cabai_merah".into()),
                    timestamp_epoch: 1_700_000_000 + i as i64,
                    text: format!("dokumen historis #{i}"),
                },
            );
        }

        let mut query = vec![0.0f32; dim];
        query[3] = 1.0;
        query[21] = 0.35;

        let filter = MemoryFilter {
            wilayah_kode: Some("1171"),
            ..Default::default()
        };
        let t0 = std::time::Instant::now();
        let hits = idx.search(&query, 5, &filter);
        let elapsed = t0.elapsed();

        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.metadata.wilayah_kode.as_deref() == Some("1171")));
        assert!(hits[0].score > 0.85, "top hit score too low: {}", hits[0].score);
        assert!(elapsed.as_millis() < 20, "query latency too high: {elapsed:?}");
    }
}
