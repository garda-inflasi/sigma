//! Monthly policy brief: facts read from the data, a narrative that may only refer to them, and the finished text.
//!
//! A narrative names every number through a placeholder `{{ID}}` of a fact. Digits outside placeholders and unknown
//! placeholders are refused, so neither the template nor a language model can bring in a number of its own.

mod fakta;
mod narasi;
mod templat;

pub use fakta::{Alert, Andil, DataPeriode, Fakta, HargaBulanan, Inflasi, JumlahAlert, Konteks, Proyeksi, Sasaran};
pub use narasi::{Bagian, Konten, Narasi, label_penyusun, render};
pub use templat::susun_templat;

use chrono::{Datelike, NaiveDate};

pub const PENYUSUN_LLM: &str = "LLM";
pub const PENYUSUN_TEMPLAT: &str = "TEMPLAT";

const BULAN: [&str; 12] = [
    "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November",
    "Desember",
];

/// First day of a month written as `YYYY-MM`.
pub fn periode(raw: &str) -> Option<NaiveDate> {
    let raw = raw.trim();
    (raw.len() == 7).then(|| NaiveDate::parse_from_str(&format!("{raw}-01"), "%Y-%m-%d").ok()).flatten()
}

/// `2026-11-01` becomes `November 2026`.
pub fn label_periode(periode: NaiveDate) -> String {
    format!("{} {}", BULAN[periode.month0() as usize], periode.year())
}

/// Display code of the brief of a month; there is one brief per month.
pub fn kode_brief(periode: NaiveDate) -> String {
    format!("PB-{}", periode.format("%Y-%m"))
}
