//! Transitive dependency boundary checker backed by `cargo metadata --format-version 1`.
//!
//! Enforces the PRD §4.1 isolation matrix without fragile regex/grep parsing of `cargo tree`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::process::Command;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Option<Resolve>,
}

#[derive(Debug, Deserialize)]
struct Package {
    id: String,
    name: String,
    manifest_path: String,
    /// Registry of a downloaded crate; workspace members have none.
    source: Option<String>,
}

/// Normal dependencies of the workspace, by crate name.
#[derive(Debug)]
pub struct Graf {
    paket: Vec<Package>,
    id_ke_nama: BTreeMap<String, String>,
    nama_ke_id: BTreeMap<String, String>,
    tepi: BTreeMap<String, Vec<String>>,
}

impl Graf {
    pub fn dari_json(json: &str) -> Result<Self, String> {
        let meta: Metadata =
            serde_json::from_str(json).map_err(|e| format!("gagal parse cargo metadata JSON: {e}"))?;
        let resolve = meta
            .resolve
            .ok_or("cargo metadata JSON tidak memuat field `resolve`")?;
        let tepi = resolve
            .nodes
            .into_iter()
            .map(|n| {
                (
                    n.id,
                    n.deps.into_iter().filter(is_normal_dep).map(|d| d.pkg).collect(),
                )
            })
            .collect();
        Ok(Self {
            id_ke_nama: meta
                .packages
                .iter()
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect(),
            nama_ke_id: meta
                .packages
                .iter()
                .map(|p| (p.name.clone(), p.id.clone()))
                .collect(),
            paket: meta.packages,
            tepi,
        })
    }

    /// Name and manifest path of every workspace member.
    pub fn paket_lokal(&self) -> Vec<(String, String)> {
        self.paket
            .iter()
            .filter(|p| p.source.is_none())
            .map(|p| (p.name.clone(), p.manifest_path.clone()))
            .collect()
    }

    /// The crates of `dilarang` that `asal` reaches, each with the chain that leads there.
    pub fn terjangkau(&self, asal: &str, dilarang: &[&str]) -> Vec<(String, Vec<String>)> {
        self.nama_ke_id
            .get(asal)
            .map(|id| find_forbidden_reachable(id, &self.tepi, &self.id_ke_nama, dilarang))
            .unwrap_or_default()
    }

    pub fn langsung(&self, asal: &str) -> Vec<String> {
        self.nama_ke_id
            .get(asal)
            .and_then(|id| self.tepi.get(id))
            .into_iter()
            .flatten()
            .filter_map(|id| self.id_ke_nama.get(id).cloned())
            .collect()
    }
}

#[derive(Debug, Deserialize)]
struct Resolve {
    nodes: Vec<ResolveNode>,
}

#[derive(Debug, Deserialize)]
struct ResolveNode {
    id: String,
    #[serde(default)]
    deps: Vec<ResolveDep>,
}

#[derive(Debug, Deserialize)]
struct ResolveDep {
    pkg: String,
    #[serde(default)]
    dep_kinds: Vec<DepKind>,
}

#[derive(Debug, Deserialize)]
struct DepKind {
    kind: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BoundaryRule {
    pub crate_name: &'static str,
    pub forbidden: &'static [&'static str],
    pub reason: &'static str,
}

/// Isolation matrix from `docs/prd-refactor-rust-architecture.md` §4.1 (plus legacy guards).
pub const RULES: &[BoundaryRule] = &[
    BoundaryRule {
        crate_name: "kernel",
        forbidden: &[
            "axum",
            "sqlx",
            "redis",
            "object_store",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "Shared kernel must remain framework- and I/O-free",
    },
    BoundaryRule {
        crate_name: "domain",
        forbidden: &[
            "axum",
            "sqlx",
            "redis",
            "object_store",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "Domain crate must remain pure",
    },
    BoundaryRule {
        crate_name: "ml-core",
        forbidden: &[
            "axum",
            "sqlx",
            "redis",
            "object_store",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "ML core crate must remain pure",
    },
    BoundaryRule {
        crate_name: "ml-domain",
        forbidden: &[
            "axum",
            "sqlx",
            "redis",
            "object_store",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "Legacy ml-domain must remain pure",
    },
    BoundaryRule {
        crate_name: "http-api",
        forbidden: &["pg-app", "pg-ml", "http-admin", "mongodb", "pgvector", "lance"],
        reason: "HTTP adapter must not pull pg-app/pg-ml or http-admin (legacy postgres-primary/redis tracked as WARN until Task 16)",
    },
    BoundaryRule {
        crate_name: "http-admin",
        forbidden: &["http-api", "mongodb", "pgvector"],
        reason: "Legacy http-admin must stay isolated from http-api",
    },
    BoundaryRule {
        crate_name: "pg-app",
        forbidden: &["axum", "ml-core", "pg-ml", "mongodb", "pgvector"],
        reason: "pg-app must not depend on axum, ml-core, or pg-ml",
    },
    BoundaryRule {
        crate_name: "pg-ml",
        forbidden: &["axum", "domain", "pg-app", "mongodb", "pgvector"],
        reason: "pg-ml must not depend on axum, domain, or pg-app",
    },
    BoundaryRule {
        crate_name: "ml",
        forbidden: &["domain", "http-api", "pg-app", "mongodb", "pgvector"],
        reason: "ml binary must remain fully isolated from web/app domain",
    },
    BoundaryRule {
        crate_name: "worker",
        forbidden: &["http-api", "ml-core", "pg-ml", "mongodb", "pgvector"],
        reason: "worker binary must not depend on http-api or ML internals",
    },
    BoundaryRule {
        crate_name: "api",
        forbidden: &["ml-core", "pg-ml", "mongodb", "pgvector"],
        reason: "api binary must not pull ml-core or pg-ml",
    },
    BoundaryRule {
        crate_name: "http-wiring",
        forbidden: &[
            "http-admin",
            "http-mobile",
            "ml-core",
            "pg-ml",
            "mongodb",
            "pgvector",
        ],
        reason: "shared composition must not know which routes a binary serves",
    },
    BoundaryRule {
        crate_name: "api-mobile",
        forbidden: &["http-admin", "ml-core", "pg-ml", "mongodb", "pgvector"],
        reason: "admin routes need a server-side client key and must never be in the mobile binary",
    },
    BoundaryRule {
        crate_name: "crawler-core",
        forbidden: &[
            "axum",
            "sqlx",
            "redis",
            "object_store",
            "reqwest",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "crawler-core must remain pure (no HTTP, DB, Redis, or object-store drivers)",
    },
    BoundaryRule {
        crate_name: "crawler",
        forbidden: &[
            "domain",
            "http-api",
            "http-admin",
            "pg-app",
            "pg-ml",
            "ml-core",
            "mongodb",
            "pgvector",
            "lance",
        ],
        reason: "crawler binary must remain isolated from web/app domain and ML internals",
    },
];

/// Return `true` if a dependency edge represents a normal runtime dependency (`kind == null`).
fn is_normal_dep(dep: &ResolveDep) -> bool {
    if dep.dep_kinds.is_empty() {
        return true;
    }
    dep.dep_kinds.iter().any(|k| k.kind.is_none())
}

/// Evaluate all isolation rules against raw `cargo metadata --format-version 1` JSON.
pub fn check_metadata_json(json_str: &str, rules: &[BoundaryRule]) -> Result<Vec<String>, String> {
    let meta: Metadata =
        serde_json::from_str(json_str).map_err(|e| format!("gagal parse cargo metadata JSON: {e}"))?;
    let resolve = meta
        .resolve
        .ok_or_else(|| "cargo metadata JSON tidak memuat field `resolve`".to_string())?;

    let mut id_to_name: BTreeMap<String, String> = BTreeMap::new();
    let mut name_to_id: BTreeMap<String, String> = BTreeMap::new();
    let mut pure_context_crates: Vec<String> = Vec::new();
    for pkg in &meta.packages {
        id_to_name.insert(pkg.id.clone(), pkg.name.clone());
        name_to_id.insert(pkg.name.clone(), pkg.id.clone());
        if pkg.manifest_path.contains("/crates/contexts/") {
            pure_context_crates.push(pkg.name.clone());
        }
    }

    let mut adj: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for node in &resolve.nodes {
        let normal_targets = node
            .deps
            .iter()
            .filter(|d| is_normal_dep(d))
            .map(|d| d.pkg.clone())
            .collect();
        adj.insert(node.id.clone(), normal_targets);
    }

    let mut violations = Vec::new();

    for rule in rules {
        let Some(root_id) = name_to_id.get(rule.crate_name) else {
            println!("[SKIP] {} (crate belum dibuat)", rule.crate_name);
            continue;
        };
        let hits = find_forbidden_reachable(root_id, &adj, &id_to_name, rule.forbidden);
        for (target, path) in hits {
            violations.push(format!(
                "[FAIL] {} -> {} (forbidden): {} | chain: {}",
                rule.crate_name,
                target,
                rule.reason,
                path.join(" -> ")
            ));
        }
        if !violations
            .iter()
            .any(|v| v.starts_with(&format!("[FAIL] {} -> ", rule.crate_name)))
        {
            println!("[OK]   {}", rule.crate_name);
        }
    }

    // Legacy guard: keep every `crates/contexts/*` free of frameworks/drivers during transition.
    let legacy_forbidden = &[
        "axum",
        "sqlx",
        "redis",
        "object_store",
        "mongodb",
        "pgvector",
        "lance",
    ];
    for ctx_name in pure_context_crates {
        if let Some(root_id) = name_to_id.get(&ctx_name) {
            for (target, path) in find_forbidden_reachable(root_id, &adj, &id_to_name, legacy_forbidden) {
                violations.push(format!(
                    "[FAIL] {} -> {} (legacy context purity) | chain: {}",
                    ctx_name,
                    target,
                    path.join(" -> ")
                ));
            }
        }
    }

    // Legacy transition tracker: report `http-api -> sqlx|redis` via G1LiveDeps until Task 16 removes it.
    if let Some(root_id) = name_to_id.get("http-api") {
        for (target, path) in find_forbidden_reachable(root_id, &adj, &id_to_name, &["sqlx", "redis"]) {
            println!(
                "[WARN-LEGACY] http-api -> {} (dihapus di Task 16 bersama G1LiveDeps) | chain: {}",
                target,
                path.join(" -> ")
            );
        }
    }

    Ok(violations)
}

fn find_forbidden_reachable(
    root_id: &str,
    adj: &BTreeMap<String, Vec<String>>,
    id_to_name: &BTreeMap<String, String>,
    forbidden: &[&str],
) -> Vec<(String, Vec<String>)> {
    let forbidden_set: BTreeSet<&str> = forbidden.iter().copied().collect();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut parent: BTreeMap<String, String> = BTreeMap::new();
    let mut queue: VecDeque<String> = VecDeque::new();
    visited.insert(root_id.to_string());
    queue.push_back(root_id.to_string());

    let mut found = Vec::new();
    while let Some(cur) = queue.pop_front() {
        let Some(neighbors) = adj.get(&cur) else {
            continue;
        };
        for next in neighbors {
            if !visited.insert(next.clone()) {
                continue;
            }
            parent.insert(next.clone(), cur.clone());
            if let Some(name) = id_to_name.get(next)
                && forbidden_set.contains(name.as_str())
            {
                let mut chain = vec![name.clone()];
                let mut walker = next.as_str();
                while let Some(prev) = parent.get(walker) {
                    if let Some(pn) = id_to_name.get(prev) {
                        chain.push(pn.clone());
                    }
                    walker = prev.as_str();
                }
                chain.reverse();
                found.push((name.clone(), chain));
                continue;
            }
            queue.push_back(next.clone());
        }
    }
    found
}

pub fn run_check() -> Result<(), String> {
    let output = Command::new("cargo")
        .args(["metadata", "--format-version", "1"])
        .output()
        .map_err(|e| format!("gagal menjalankan `cargo metadata`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`cargo metadata` gagal: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let json_str =
        String::from_utf8(output.stdout).map_err(|e| format!("output cargo metadata bukan UTF-8: {e}"))?;
    let mut violations = check_metadata_json(&json_str, RULES)?;
    let aturan = crate::aturan::periksa(&Graf::dari_json(&json_str)?);
    if aturan.is_empty() {
        println!("[OK]   R1-R6");
    }
    violations.extend(aturan);
    let akar = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    violations.extend(crate::sql_bintang::periksa(&akar)?);
    violations.extend(crate::mobile::periksa(&akar)?);
    if violations.is_empty() {
        println!("check-arch: SEMUA BATAS ARSITEKTUR LULUS");
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_transitive_feature_unification_leak_ml_to_domain() {
        let sample = r#"{
            "packages": [
                { "id": "ml", "name": "ml", "manifest_path": "/repo/apps/ml/Cargo.toml" },
                { "id": "infra", "name": "infra-clients", "manifest_path": "/repo/crates/infra-clients/Cargo.toml" },
                { "id": "dom", "name": "domain", "manifest_path": "/repo/crates/domain/Cargo.toml" }
            ],
            "resolve": {
                "nodes": [
                    { "id": "ml", "deps": [{ "pkg": "infra", "dep_kinds": [{ "kind": null }] }] },
                    { "id": "infra", "deps": [{ "pkg": "dom", "dep_kinds": [{ "kind": null }] }] },
                    { "id": "dom", "deps": [] }
                ]
            }
        }"#;
        let v = check_metadata_json(sample, RULES).expect("valid json");
        assert_eq!(v.len(), 1);
        assert!(v[0].contains("ml -> domain"));
    }

    #[test]
    fn detects_pg_app_to_pg_ml_and_kernel_to_axum_mongodb() {
        let sample = r#"{
            "packages": [
                { "id": "pgapp", "name": "pg-app", "manifest_path": "/repo/crates/pg-app/Cargo.toml" },
                { "id": "pgml", "name": "pg-ml", "manifest_path": "/repo/crates/pg-ml/Cargo.toml" },
                { "id": "kern", "name": "kernel", "manifest_path": "/repo/crates/kernel/Cargo.toml" },
                { "id": "ax", "name": "axum", "manifest_path": "/cargo/axum/Cargo.toml" },
                { "id": "mg", "name": "mongodb", "manifest_path": "/cargo/mongodb/Cargo.toml" }
            ],
            "resolve": {
                "nodes": [
                    { "id": "pgapp", "deps": [{ "pkg": "pgml", "dep_kinds": [{ "kind": null }] }] },
                    { "id": "pgml", "deps": [] },
                    { "id": "kern", "deps": [
                        { "pkg": "ax", "dep_kinds": [{ "kind": null }] },
                        { "pkg": "mg", "dep_kinds": [{ "kind": null }] }
                    ] },
                    { "id": "ax", "deps": [] },
                    { "id": "mg", "deps": [] }
                ]
            }
        }"#;
        let v = check_metadata_json(sample, RULES).expect("valid json");
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn ignores_dev_dependencies_when_checking_runtime_isolation() {
        let sample = r#"{
            "packages": [
                { "id": "kern", "name": "kernel", "manifest_path": "/repo/crates/kernel/Cargo.toml" },
                { "id": "ax", "name": "axum", "manifest_path": "/cargo/axum/Cargo.toml" }
            ],
            "resolve": {
                "nodes": [
                    { "id": "kern", "deps": [{ "pkg": "ax", "dep_kinds": [{ "kind": "dev" }] }] },
                    { "id": "ax", "deps": [] }
                ]
            }
        }"#;
        let v = check_metadata_json(sample, RULES).expect("valid json");
        assert!(v.is_empty());
    }
}
