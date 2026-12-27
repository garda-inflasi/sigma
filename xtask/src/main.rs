//! Lightweight CI governance CLI (`cargo xtask check-arch` | `cargo xtask parity-check`).

mod aturan;
mod layer_boundaries;
mod mobile;
mod parity_check;
mod sql_bintang;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().map(String::as_str) else {
        eprintln!("penggunaan: cargo xtask <check-arch|parity-check>");
        return ExitCode::FAILURE;
    };

    match cmd {
        "check-arch" => match layer_boundaries::run_check() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("check-arch GAGAL:\n{err}");
                ExitCode::FAILURE
            }
        },
        "parity-check" => match parity_check::run_scaffold(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("parity-check GAGAL:\n{err}");
                ExitCode::FAILURE
            }
        },
        other => {
            eprintln!("subcommand tidak dikenal: {other} (gunakan check-arch | parity-check)");
            ExitCode::FAILURE
        }
    }
}
