//! Rules R1–R6 of the modular monolith (`docs/prd-api-mobile.md` §8), checked transitively on normal dependencies.
//! R5 for each binary is the `forbidden` list of its [`crate::layer_boundaries::RULES`] entry. R7 is in `sql_bintang`.

use crate::layer_boundaries::Graf;

/// R1: no runtime, transport or driver behind the kernel or a context.
const INFRA: &[&str] = &[
    "tokio", "sqlx", "fred", "redis", "axum", "tower", "hyper", "reqwest", "tonic", "prost", "rustls",
];

/// Crates outside `crates/adapters` and `apps` that do I/O or assemble the application.
const LAPIS_LUAR: &[&str] = &[
    "runtime",
    "testkit",
    "infra-clients",
    "pg-shared",
    "pg-app",
    "pg-ml",
    "xtask",
];

/// Shared by every HTTP application, so not an application themselves.
const HTTP_BERSAMA: &[&str] = &["http-core", "http-wiring"];

/// Known R4 violations. Remove the entry together with the dependency: an entry that no longer applies fails too.
const PENGECUALIAN_R4: &[(&str, &str)] = &[
    // The mobile routes whose context has not been moved yet are still served by the web handlers.
    ("http-mobile", "http-api"),
];

fn di(manifest: &str, folder: &str) -> bool {
    manifest.replace('\\', "/").contains(folder)
}

pub fn periksa(g: &Graf) -> Vec<String> {
    periksa_dengan(g, PENGECUALIAN_R4)
}

fn periksa_dengan(g: &Graf, pengecualian: &[(&str, &str)]) -> Vec<String> {
    let lokal = g.paket_lokal();
    let nama_di = |folder: &str| -> Vec<&str> {
        lokal
            .iter()
            .filter(|(_, m)| di(m, folder))
            .map(|(n, _)| n.as_str())
            .collect()
    };
    let konteks = nama_di("/crates/contexts/");
    let mut luar = nama_di("/crates/adapters/");
    luar.extend(nama_di("/apps/"));
    luar.extend(LAPIS_LUAR);
    let http_app: Vec<&str> = nama_di("/crates/adapters/http-")
        .into_iter()
        .filter(|n| !HTTP_BERSAMA.contains(n))
        .collect();

    let mut salah = Vec::new();
    let mut cek = |aturan: &str, asal: &str, dilarang: &[&str]| {
        for (_, rantai) in g.terjangkau(asal, dilarang) {
            salah.push(format!("[FAIL] {aturan} {}", rantai.join(" -> ")));
        }
    };
    for asal in konteks.iter().copied().chain(["kernel"]) {
        cek("R1", asal, INFRA);
        cek("R2", asal, &luar);
    }
    cek("R3", "kernel", &konteks);
    cek("R4", "http-core", &http_app);

    for asal in &http_app {
        for (tujuan, rantai) in g.terjangkau(asal, &http_app) {
            if !pengecualian.contains(&(*asal, tujuan.as_str())) {
                salah.push(format!("[FAIL] R4 {}", rantai.join(" -> ")));
            }
        }
    }
    for (asal, tujuan) in pengecualian {
        if g.terjangkau(asal, &[tujuan]).is_empty() {
            salah.push(format!(
                "[FAIL] R4 pengecualian {asal} -> {tujuan} sudah tidak berlaku; hapus dari daftar"
            ));
        } else {
            println!("[PENGECUALIAN] R4 {asal} -> {tujuan}");
        }
    }
    for (asal, _) in &lokal {
        if g.langsung(asal).iter().any(|n| n == "testkit") {
            salah.push(format!(
                "[FAIL] R6 {asal} -> testkit (hanya boleh dev-dependency)"
            ));
        }
    }
    salah
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Graph from `(crate, folder, normal dependencies)`; the dev dependencies are given apart.
    fn graf(paket: &[(&str, &str, &[&str])], dev: &[(&str, &str)]) -> Graf {
        let packages: Vec<_> = paket
            .iter()
            .map(|(n, folder, _)| {
                serde_json::json!({ "id": n, "name": n, "manifest_path": format!("{folder}/{n}/Cargo.toml"),
                    "source": if folder.starts_with("/repo") { None } else { Some("registry") } })
            })
            .collect();
        let nodes: Vec<_> = paket
            .iter()
            .map(|(n, _, deps)| {
                let mut semua: Vec<_> = deps
                    .iter()
                    .map(|d| serde_json::json!({ "pkg": d, "dep_kinds": [{ "kind": null }] }))
                    .collect();
                semua.extend(
                    dev.iter()
                        .filter(|(a, _)| a == n)
                        .map(|(_, d)| serde_json::json!({ "pkg": d, "dep_kinds": [{ "kind": "dev" }] })),
                );
                serde_json::json!({ "id": n, "deps": semua })
            })
            .collect();
        Graf::dari_json(
            &serde_json::json!({ "packages": packages, "resolve": { "nodes": nodes } }).to_string(),
        )
        .unwrap()
    }

    const K: &str = "/repo/crates";
    const C: &str = "/repo/crates/contexts";
    const A: &str = "/repo/crates/adapters";
    const L: &str = "/cargo";

    fn hanya(aturan: &str, paket: &[(&str, &str, &[&str])]) {
        let salah = periksa_dengan(&graf(paket, &[]), &[]);
        assert!(!salah.is_empty(), "{aturan} tidak tertangkap");
        assert!(
            salah.iter().all(|s| s.contains(&format!("] {aturan} "))),
            "{aturan}: {salah:?}"
        );
    }

    #[test]
    fn a_clean_graph_passes() {
        let g = graf(
            &[
                ("kernel", K, &["serde"]),
                ("harga", C, &["kernel"]),
                ("testkit", K, &["kernel"]),
                ("http-core", A, &["kernel", "axum"]),
                ("http-api", A, &["http-core", "harga"]),
                ("http-mobile", A, &["http-core", "harga"]),
                ("serde", L, &[]),
                ("axum", L, &["tokio"]),
                ("tokio", L, &[]),
            ],
            &[("http-api", "testkit"), ("harga", "testkit")],
        );
        assert_eq!(periksa_dengan(&g, &[]), Vec::<String>::new());
    }

    #[test]
    fn r1_finds_a_driver_behind_another_library() {
        hanya(
            "R1",
            &[
                ("kernel", K, &[]),
                ("harga", C, &["klien"]),
                ("klien", L, &["tokio"]),
                ("tokio", L, &[]),
            ],
        );
    }

    #[test]
    fn r2_finds_an_adapter_or_the_runtime_behind_a_context() {
        hanya(
            "R2",
            &[("kernel", K, &[]), ("harga", C, &["email"]), ("email", A, &[])],
        );
        hanya("R2", &[("kernel", K, &["runtime"]), ("runtime", K, &[])]);
    }

    #[test]
    fn r3_finds_a_context_behind_the_kernel() {
        hanya("R3", &[("kernel", K, &["harga"]), ("harga", C, &[])]);
    }

    #[test]
    fn r4_finds_http_applications_that_share_code() {
        hanya(
            "R4",
            &[
                ("kernel", K, &[]),
                ("http-admin", A, &["http-api"]),
                ("http-api", A, &[]),
            ],
        );
        hanya(
            "R4",
            &[
                ("kernel", K, &[]),
                ("http-core", A, &["http-api"]),
                ("http-api", A, &[]),
            ],
        );
    }

    #[test]
    fn r4_exception_covers_only_its_own_pair_and_must_still_be_needed() {
        let pasangan = [("http-mobile", "http-api")];
        let dipakai: &[(&str, &str, &[&str])] = &[("http-mobile", A, &["http-api"]), ("http-api", A, &[])];
        assert!(periksa_dengan(&graf(dipakai, &[]), &pasangan).is_empty());
        let usang: &[(&str, &str, &[&str])] = &[("http-mobile", A, &[]), ("http-api", A, &[])];
        assert_eq!(periksa_dengan(&graf(usang, &[]), &pasangan).len(), 1);
        let terbalik: &[(&str, &str, &[&str])] = &[
            ("http-mobile", A, &["http-api"]),
            ("http-api", A, &["http-admin"]),
            ("http-admin", A, &[]),
        ];
        let salah = periksa_dengan(&graf(terbalik, &[]), &pasangan);
        assert_eq!(salah, ["[FAIL] R4 http-api -> http-admin"]);
    }

    #[test]
    fn r6_finds_testkit_as_a_normal_dependency() {
        hanya(
            "R6",
            &[
                ("kernel", K, &[]),
                ("worker", "/repo/apps", &["testkit"]),
                ("testkit", K, &[]),
            ],
        );
    }
}
