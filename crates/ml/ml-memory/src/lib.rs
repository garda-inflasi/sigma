//! S3-native RAG & outcome memory crate for `mlv2` (milestone M6, target 500k vectors).
//!
//! Architecture:
//! - Source of truth (immutable, S3): `embeddings.safetensors` (`f16` — 50% RAM/S3 savings) + `metadata.parquet` (zstd).
//! - Pre-filter metadata: compact column arrays in RAM (~10–20 MB for 500k rows).
//! - Search: fast exact cosine over `f16` shards; feature flag `usearch` adds `.usearch` HNSW index for 500k+ sub-3ms ANN.
//! - Zero `pgvector`, zero MongoDB, zero Lance daemon.

pub mod hnsw_index;
pub mod shard;
#[cfg(feature = "usearch")]
pub mod usearch_index;

pub use ml_domain;
