//! Kalender Aceh: holidays, traditions, disasters and recovery phases, one source for the web and the ML features.
//!
//! Pure rules, no I/O: checking an event ([`isian`]), who may do what in which state ([`alur`]), the Hijri calendar
//! and copying a year ([`hijriah`], [`salin`]), import rows ([`impor`]) and what a year still misses
//! ([`kelengkapan`]).

pub mod alur;
pub mod fase;
pub mod galat;
pub mod hijriah;
pub mod impor;
pub mod isian;
pub mod kelengkapan;
pub mod regulasi;
pub mod salin;

pub use alur::{Aksi, periksa_aksi, periksa_pemutus};
pub use galat::Galat;
pub use isian::{GalatIsian, Isian, RincianBencana};

/// Categories of an event.
pub const KATEGORI: &[&str] = &[
    "LIBUR_NASIONAL",
    "CUTI_BERSAMA",
    "LIBUR_DAERAH",
    "KEAGAMAAN",
    "TRADISI",
    "PERINGATAN",
    "EVENT",
    "PANEN",
    "BENCANA",
];
/// Categories that need a regulation before they can be approved; they are always a day off.
pub const WAJIB_REGULASI: &[&str] = &["LIBUR_NASIONAL", "CUTI_BERSAMA", "LIBUR_DAERAH"];
pub const STATUS: &[&str] = &["DRAF", "DIAJUKAN", "DISETUJUI", "DITOLAK", "DIARSIPKAN"];
pub const BENCANA: &str = "BENCANA";
/// Events a price movement needs before a pattern is shown.
pub const MIN_KEJADIAN: i64 = 3;
