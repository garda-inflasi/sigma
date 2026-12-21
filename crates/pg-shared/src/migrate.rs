//! Single-source-of-truth migration directory reference (`crates/pg-shared/migrations/`).
//!
//! During Go <-> Rust coexistence, `crates/pg-shared/migrations` symlinks directly to
//! `db/migrations` so there is never a duplicated or divergent SQL migration history.

use std::path::Path;

use kernel::KernelError;

pub const MIGRATIONS_DIR: &str = "crates/pg-shared/migrations";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSummary {
    pub count: usize,
    pub latest_version: Option<i64>,
}

/// Enumerate ordered SQL migration versions from a directory without modifying schema state.
pub fn list_migration_versions(dir: &Path) -> Result<MigrationSummary, KernelError> {
    let entries = std::fs::read_dir(dir).map_err(|e| {
        KernelError::Internal(format!("gagal membaca direktori migrasi {}: {e}", dir.display()))
    })?;
    let mut versions = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("sql") {
            continue;
        }
        if let Some(ver) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.split('_').next())
            .and_then(|s| s.parse::<i64>().ok())
        {
            versions.push(ver);
        }
    }
    versions.sort_unstable();
    Ok(MigrationSummary {
        count: versions.len(),
        latest_version: versions.last().copied(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_migrations_symlink_exposes_sql_files() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
        let summary = list_migration_versions(&path);
        assert!(summary.is_ok(), "migrations dir harus terbaca: {summary:?}");
        if let Ok(s) = summary {
            assert!(s.count > 0);
            assert!(s.latest_version.is_some_and(|v| v >= 137));
        }
    }
}
