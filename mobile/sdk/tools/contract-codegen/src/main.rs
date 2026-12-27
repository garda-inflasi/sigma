//! `cargo run -p contract-codegen` rewrites `garda-sdk/src/contract/`; `-- check` fails when it is stale.

mod error_codes;
mod types;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

const HEADER: &str =
    "// Generated from openapi/mobile.json by `cargo run -p contract-codegen`. Do not edit.\n\n";

type CodegenResult<T> = Result<T, String>;

fn generate(contract: &Value) -> CodegenResult<[(&'static str, String); 2]> {
    Ok([
        ("types.rs", format!("{HEADER}{}", types::generate(contract)?)),
        (
            "error_codes.rs",
            format!("{HEADER}{}", error_codes::generate(contract)?),
        ),
    ])
}

fn run(is_check: bool) -> CodegenResult<()> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    // CONTRACT_PATH lets a test point the check at a changed contract.
    let source_path = std::env::var_os("CONTRACT_PATH").map_or_else(
        || crate_dir.join("../../../../openapi/mobile.json"),
        PathBuf::from,
    );
    let text =
        std::fs::read_to_string(&source_path).map_err(|e| format!("{}: {e}", source_path.display()))?;
    let contract: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let target = crate_dir.join("../../crates/garda-sdk/src/contract");
    let mut stale = Vec::new();
    for (name, body) in generate(&contract)? {
        let path = target.join(name);
        if !is_check {
            std::fs::write(&path, body).map_err(|e| e.to_string())?;
        } else if std::fs::read_to_string(&path).ok().as_ref() != Some(&body) {
            stale.push(name);
        }
    }
    if stale.is_empty() {
        return Ok(());
    }
    Err(format!("{} is stale: run make app/contract", stale.join(", ")))
}

fn main() -> ExitCode {
    match run(std::env::args().nth(1).as_deref() == Some("check")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("contract-codegen: {e}");
            ExitCode::FAILURE
        }
    }
}
