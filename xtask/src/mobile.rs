//! Batas antara server dan SDK aplikasi (`mobile/sdk`), dan arah dependensi di dalam SDK.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct Metadata {
    packages: Vec<Paket>,
}

#[derive(Debug, Deserialize)]
struct Paket {
    name: String,
    dependencies: Vec<Dependensi>,
}

#[derive(Debug, Deserialize)]
struct Dependensi {
    name: String,
    /// `null`, `dev`, atau `build`.
    kind: Option<String>,
    path: Option<PathBuf>,
}

/// Dependensi langsung yang boleh dipakai di luar tes. Jaringan, basis data, dan jembatan Dart hanya di crate luarnya.
const IZIN: &[(&str, &[&str])] = &[(
    "garda-sdk",
    &[
        "async-lock",
        "async-trait",
        "chrono",
        "json-serde",
        "serde",
        "serde_json",
        "tracing",
        "uuid",
        "zeroize",
    ],
)];
/// Crate SDK yang tidak boleh dirujuk oleh crate SDK lain.
const TERLARANG: &[(&str, &[&str])] = &[("garda-sdk-adapters", &["garda-sdk-ffi", "flutter_rust_bridge"])];

fn metadata(folder: &Path) -> Result<Metadata, String> {
    let keluaran = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(folder)
        .output()
        .map_err(|e| format!("gagal menjalankan `cargo metadata`: {e}"))?;
    if !keluaran.status.success() {
        return Err(String::from_utf8_lossy(&keluaran.stderr).into_owned());
    }
    serde_json::from_slice(&keluaran.stdout).map_err(|e| format!("cargo metadata: {e}"))
}

fn langgar(server: &Metadata, sdk: &Metadata, mobile: &Path) -> Vec<String> {
    let mut hasil = Vec::new();
    for (meta, is_sdk) in [(server, false), (sdk, true)] {
        for (p, d) in meta
            .packages
            .iter()
            .flat_map(|p| p.dependencies.iter().map(move |d| (p, d)))
        {
            if d.path.as_ref().is_some_and(|j| j.starts_with(mobile) != is_sdk) {
                let batas = if is_sdk {
                    "SDK tidak boleh merujuk ke luar mobile/"
                } else {
                    "server tidak boleh merujuk mobile/"
                };
                hasil.push(format!("[FAIL] {} -> {}: {batas}", p.name, d.name));
            }
        }
    }
    for p in &sdk.packages {
        let izin = IZIN.iter().find(|(n, _)| *n == p.name).map(|(_, i)| *i);
        let terlarang = TERLARANG
            .iter()
            .find(|(n, _)| *n == p.name)
            .map_or(&[][..], |(_, t)| *t);
        for d in p.dependencies.iter().filter(|d| d.kind.as_deref() != Some("dev")) {
            let nama = d.name.as_str();
            if izin.is_some_and(|i| !i.contains(&nama)) || terlarang.contains(&nama) {
                hasil.push(format!("[FAIL] {} -> {nama}: di luar lapisannya", p.name));
            }
        }
    }
    hasil
}

pub fn periksa(akar: &Path) -> Result<Vec<String>, String> {
    let akar = akar.canonicalize().map_err(|e| e.to_string())?;
    let mobile = akar.join("mobile");
    let sdk = metadata(&mobile.join("sdk"))?;
    for (nama, _) in IZIN.iter().chain(TERLARANG) {
        if !sdk.packages.iter().any(|p| p.name == *nama) {
            return Err(format!(
                "crate {nama} tidak ada di mobile/sdk; perbarui xtask/src/mobile.rs"
            ));
        }
    }
    let hasil = langgar(&metadata(&akar)?, &sdk, &mobile);
    if hasil.is_empty() {
        println!("[OK]   mobile");
    }
    Ok(hasil)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(paket: &str, deps: &str) -> Metadata {
        serde_json::from_str(&format!(
            r#"{{"packages":[{{"name":"{paket}","dependencies":[{deps}]}}]}}"#
        ))
        .unwrap()
    }

    fn coba(server: &str, paket: &str, deps: &str) -> usize {
        langgar(&meta("api", server), &meta(paket, deps), Path::new("/r/mobile")).len()
    }

    #[test]
    fn paths_do_not_cross_the_border() {
        let dalam = r#"{"name":"garda-sdk","kind":null,"path":"/r/mobile/sdk/crates/garda-sdk"}"#;
        let luar = r#"{"name":"domain","kind":"dev","path":"/r/crates/domain"}"#;
        assert_eq!(coba(luar, "x", dalam), 0);
        assert_eq!(coba("", "x", luar), 1);
        assert_eq!(coba(dalam, "x", ""), 1);
    }

    #[test]
    fn the_core_accepts_only_listed_crates_outside_tests() {
        let dep = |nama: &str, kind: &str| format!(r#"{{"name":"{nama}","kind":{kind},"path":null}}"#);
        assert_eq!(coba("", "garda-sdk", &dep("serde", "null")), 0);
        assert_eq!(coba("", "garda-sdk", &dep("tokio", "\"dev\"")), 0);
        assert_eq!(coba("", "garda-sdk", &dep("reqwest", "null")), 1);
        assert_eq!(coba("", "garda-sdk", &dep("cc", "\"build\"")), 1);
        assert_eq!(
            coba("", "garda-sdk-adapters", &dep("flutter_rust_bridge", "null")),
            1
        );
    }
}
