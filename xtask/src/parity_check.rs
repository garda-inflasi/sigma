//! Go <-> Rust HTTP parity checker scaffold (configured endpoints & JSON diff).

pub fn run_scaffold(args: &[String]) -> Result<(), String> {
    let go_base = args
        .first()
        .map(String::as_str)
        .unwrap_or("http://localhost:8080");
    let rust_base = args.get(1).map(String::as_str).unwrap_or("http://localhost:8080");
    println!(
        "parity-check scaffold siap (go={go_base}, rust={rust_base}). Gunakan skrip parity Go<->Rust atau Playwright E2E untuk perbandingan live."
    );
    Ok(())
}
