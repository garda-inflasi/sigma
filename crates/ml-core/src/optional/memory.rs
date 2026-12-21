//! Memory / RAG retrieval contract (`#[cfg(feature = "rag")]`), referencing compact pre-filter.

pub const FEATURE_NAME: &str = "rag";

pub fn has_candidate_matches(matching_count: usize) -> bool {
    matching_count > 0
}
