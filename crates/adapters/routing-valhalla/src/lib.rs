//! Valhalla routing adapter: the engine client ([`klien`]) and the trip service ([`layanan`]) that joins roads,
//! detours around `gangguan_jalan` and ferry crossings. When the engine is missing or silent every answer is a
//! marked haversine estimate.

pub mod klien;
pub mod layanan;

pub use klien::{GalatMesin, Lingkaran, Matriks, Profil, ValhallaAdapter};
pub use layanan::{
    HasilPerjalanan, HasilWilayah, JaringanLaut, Moda, PermintaanRute, Segmen, StatusMesin, TitikBernama,
};
