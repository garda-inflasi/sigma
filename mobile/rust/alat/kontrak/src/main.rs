//! `cargo run -p kontrak` menulis ulang `garda-sdk/src/kontrak/`; `-- periksa` gagal bila isinya usang.

mod galat;
mod tipe;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

const KEPALA: &str =
    "// Dihasilkan dari openapi/mobile.json oleh `cargo run -p kontrak`. Jangan diubah dengan tangan.\n\n";

type Hasil<T> = Result<T, String>;

fn hasilkan(kontrak: &Value) -> Hasil<[(&'static str, String); 2]> {
    Ok([
        ("tipe.rs", format!("{KEPALA}{}", tipe::hasilkan(kontrak)?)),
        ("kode_galat.rs", format!("{KEPALA}{}", galat::hasilkan(kontrak)?)),
    ])
}

fn jalankan(is_periksa: bool) -> Hasil<()> {
    let sini = Path::new(env!("CARGO_MANIFEST_DIR"));
    // KONTRAK dipakai untuk membuktikan bahwa kontrak yang berubah menggagalkan pemeriksaan.
    let asal = std::env::var_os("KONTRAK")
        .map_or_else(|| sini.join("../../../../openapi/mobile.json"), PathBuf::from);
    let teks = std::fs::read_to_string(&asal).map_err(|e| format!("{}: {e}", asal.display()))?;
    let kontrak: Value = serde_json::from_str(&teks).map_err(|e| e.to_string())?;
    let tujuan = sini.join("../../crates/garda-sdk/src/kontrak");
    let mut usang = Vec::new();
    for (nama, isi) in hasilkan(&kontrak)? {
        let berkas = tujuan.join(nama);
        if !is_periksa {
            std::fs::write(&berkas, isi).map_err(|e| e.to_string())?;
        } else if std::fs::read_to_string(&berkas).ok().as_ref() != Some(&isi) {
            usang.push(nama);
        }
    }
    if usang.is_empty() {
        return Ok(());
    }
    Err(format!("{} usang: jalankan make app/kontrak", usang.join(", ")))
}

fn main() -> ExitCode {
    match jalankan(std::env::args().nth(1).as_deref() == Some("periksa")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("kontrak: {e}");
            ExitCode::FAILURE
        }
    }
}
