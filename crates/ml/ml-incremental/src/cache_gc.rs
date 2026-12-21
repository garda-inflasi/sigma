//! Local NVMe shard cache garbage collector (`28.1`):
//! prunes unreferenced/expired shard directories while strictly protecting every shard
//! referenced by the active `manifest.json`.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedShardEntry {
    pub key: String,
    pub size_bytes: u64,
    pub last_access_epoch: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GcPlan {
    pub keep: Vec<String>,
    pub delete: Vec<String>,
    pub reclaimed_bytes: u64,
}

/// Plan safe garbage collection over locally cached shards.
/// Active manifest shards are NEVER evicted regardless of age or budget.
pub fn plan_cache_gc(
    cached: &[CachedShardEntry],
    active_keys: &HashSet<String>,
    max_age_secs: i64,
    now_epoch: i64,
    max_bytes: u64,
) -> GcPlan {
    let mut keep = Vec::new();
    let mut delete = Vec::new();
    let mut reclaimed_bytes = 0u64;
    let mut pinned_bytes = 0u64;
    let mut candidates: Vec<&CachedShardEntry> = Vec::new();

    for entry in cached {
        if active_keys.contains(&entry.key) {
            keep.push(entry.key.clone());
            pinned_bytes = pinned_bytes.saturating_add(entry.size_bytes);
        } else if now_epoch.saturating_sub(entry.last_access_epoch) > max_age_secs {
            delete.push(entry.key.clone());
            reclaimed_bytes = reclaimed_bytes.saturating_add(entry.size_bytes);
        } else {
            candidates.push(entry);
        }
    }

    // Evict oldest inactive shards if remaining total exceeds `max_bytes`.
    candidates.sort_by_key(|e| e.last_access_epoch);
    let mut used = pinned_bytes + candidates.iter().map(|e| e.size_bytes).sum::<u64>();
    for entry in candidates {
        if used > max_bytes {
            delete.push(entry.key.clone());
            reclaimed_bytes = reclaimed_bytes.saturating_add(entry.size_bytes);
            used = used.saturating_sub(entry.size_bytes);
        } else {
            keep.push(entry.key.clone());
        }
    }

    GcPlan {
        keep,
        delete,
        reclaimed_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gc_never_evicts_active_manifest_shards_and_reclaims_stale_ones() {
        let active = HashSet::from(["shard-active".to_string()]);
        let cached = vec![
            CachedShardEntry { key: "shard-active".into(), size_bytes: 500, last_access_epoch: 0 },
            CachedShardEntry { key: "shard-stale".into(), size_bytes: 300, last_access_epoch: 10 },
            CachedShardEntry { key: "shard-recent".into(), size_bytes: 400, last_access_epoch: 990 },
        ];
        let plan = plan_cache_gc(&cached, &active, 100, 1000, 800);
        assert!(plan.keep.contains(&"shard-active".to_string()));
        assert!(plan.delete.contains(&"shard-stale".to_string()));
        assert_eq!(plan.reclaimed_bytes, 700);
    }
}
