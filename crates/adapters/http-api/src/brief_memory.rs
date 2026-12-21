//! S3-native RAG memory retriever (`ml-memory`: pure-Rust `HnswIndex` + `f16` `.safetensors`)
//! integrated into `POST /v1/policy-brief/generate` (`28.5`).

use std::sync::RwLock;

use ml_memory::hnsw_index::HnswIndex;
use ml_memory::shard::{
    MemoryFilter, MemoryMetadata, decode_embeddings_f16_safetensors,
    encode_embeddings_f16_safetensors,
};
use serde::Serialize;

pub const BRIEF_MEMORY_DIM: usize = 64;

#[derive(Debug, Clone, Serialize)]
pub struct MemoryContextHit {
    pub id: String,
    pub source_type: String,
    pub wilayah_kode: Option<String>,
    pub komoditas_kode: Option<String>,
    pub score: f32,
    pub text: String,
}

/// Deterministic offline character-trigram hash embedding (`D = 64`, normalized L2).
/// Guarantees zero external embedding API dependency and exact reproducible retrieval.
pub fn embed_text_local(text: &str) -> Vec<f32> {
    let mut v = vec![0.0f32; BRIEF_MEMORY_DIM];
    let lower = text.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    if bytes.is_empty() {
        v[0] = 1.0;
        return v;
    }
    for w in bytes.windows(3.min(bytes.len())) {
        let mut h: u64 = 14_695_981_039_346_656_037;
        for &b in w {
            h ^= u64::from(b);
            h = h.wrapping_mul(1_099_511_628_211);
        }
        let slot = (h as usize) % BRIEF_MEMORY_DIM;
        let sign = if (h >> 63) == 0 { 1.0 } else { -1.0 };
        v[slot] += sign;
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
    for x in &mut v {
        *x /= norm;
    }
    v
}

/// Thread-safe HNSW + `f16` `.safetensors` memory retriever backing policy-brief RAG.
#[derive(Debug)]
pub struct BriefMemoryRetriever {
    index: RwLock<HnswIndex>,
    pub shard_bytes_len: usize,
}

impl BriefMemoryRetriever {
    /// Build a retriever backed by verified `f16` `.safetensors` shard roundtrip.
    pub fn from_records(records: Vec<MemoryMetadata>) -> Result<Self, String> {
        let raw_vecs: Vec<Vec<f32>> = records
            .iter()
            .map(|r| {
                let text = format!(
                    "{} {} {} {}",
                    r.source_type,
                    r.wilayah_kode.as_deref().unwrap_or(""),
                    r.komoditas_kode.as_deref().unwrap_or(""),
                    r.text
                );
                embed_text_local(&text)
            })
            .collect();

        // Persist through `f16` `.safetensors` encoder/decoder (50% size reduction, zero pickle).
        let encoded = encode_embeddings_f16_safetensors(&raw_vecs, BRIEF_MEMORY_DIM)
            .map_err(|e| e.to_string())?;
        let (flat_f16, _rows, dim) = decode_embeddings_f16_safetensors(&encoded)
            .map_err(|e| e.to_string())?;

        let mut idx = HnswIndex::new(dim, 16, 48, 32);
        for (chunk, meta) in flat_f16.chunks_exact(dim).zip(records) {
            let vec: Vec<f32> = chunk.iter().map(|h| h.to_f32()).collect();
            idx.add(&vec, meta);
        }
        Ok(Self {
            index: RwLock::new(idx),
            shard_bytes_len: encoded.len(),
        })
    }

    /// Seeded baseline memory of Aceh inflation interventions & EWS outcomes.
    pub fn seeded_default() -> Self {
        let records = vec![
            MemoryMetadata {
                id: "MEM-INT-001".into(),
                source_type: "intervensi".into(),
                wilayah_kode: Some("1171".into()),
                komoditas_kode: Some("cabai_merah".into()),
                timestamp_epoch: 1_730_000_000,
                text: "Operasi pasar cabai merah Banda Aceh menurunkan harga 6,4% dalam 10 hari pasca lonjakan curah hujan.".into(),
            },
            MemoryMetadata {
                id: "MEM-EWS-002".into(),
                source_type: "ews".into(),
                wilayah_kode: Some("1174".into()),
                komoditas_kode: Some("beras".into()),
                timestamp_epoch: 1_731_000_000,
                text: "Alert SIAGA beras Lhokseumawe dipicu keterlambatan distribusi jalur timur; realokasi stok Bulog menahan inflasi bulanan.".into(),
            },
            MemoryMetadata {
                id: "MEM-INT-003".into(),
                source_type: "intervensi".into(),
                wilayah_kode: Some("1171".into()),
                komoditas_kode: Some("bawang_merah".into()),
                timestamp_epoch: 1_732_000_000,
                text: "KAD pasokan bawang merah dari sentra produksi menekan deviasi harga dari +18% menjadi +4% dalam 2 minggu.".into(),
            },
            MemoryMetadata {
                id: "MEM-EWS-004".into(),
                source_type: "ews".into(),
                wilayah_kode: None,
                komoditas_kode: Some("cabai_merah".into()),
                timestamp_epoch: 1_733_000_000,
                text: "Pola musiman menjelang hari besar keagamaan menaikkan permintaan cabai merah 12–15% di seluruh pasar pantauan Aceh.".into(),
            },
        ];
        Self::from_records(records).expect("default seeded brief memory")
    }

    pub fn len(&self) -> usize {
        self.index.read().map(|g| g.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Retrieve top-`k` historical EWS/intervensi contexts matching region/commodity query.
    pub fn retrieve_context(&self, wilayah: &str, komoditas: &str, k: usize) -> Vec<MemoryContextHit> {
        let query = embed_text_local(&format!("intervensi ews {wilayah} {komoditas}"));
        let guard = match self.index.read() {
            Ok(g) => g,
            Err(_) => return Vec::new(),
        };
        let filter = MemoryFilter::default();
        guard
            .search(&query, k.clamp(1, 10), &filter)
            .into_iter()
            .map(|h| MemoryContextHit {
                id: h.id,
                source_type: h.metadata.source_type,
                wilayah_kode: h.metadata.wilayah_kode,
                komoditas_kode: h.metadata.komoditas_kode,
                score: (h.score * 1000.0).round() / 1000.0,
                text: h.metadata.text,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brief_memory_roundtrips_f16_safetensors_and_retrieves_hits() {
        let mem = BriefMemoryRetriever::seeded_default();
        assert_eq!(mem.len(), 4);
        assert!(mem.shard_bytes_len > 0);
        let hits = mem.retrieve_context("Banda Aceh", "cabai_merah", 3);
        assert_eq!(hits.len(), 3);
        assert!(!hits[0].text.is_empty());
    }
}
