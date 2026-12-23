//! Indicative rice balance from published BPS figures, for the period in which no official food balance is loaded.
//!
//! Production is the provincial paddy harvest (GKG) turned into rice; the need side is household consumption only
//! (Susenas), so restaurants, food industry, seed and losses are NOT included. The result is therefore a comparison
//! of two published numbers, never a surplus figure, and it is not written to `neraca_pangan`.

use serde::{Deserialize, Serialize};

/// Tonnes of rice per tonne of dry milled paddy (GKG). Derived from the BPS Aceh release for 2025: 1,615.20 thousand
/// tonnes GKG equal 930.49 thousand tonnes of rice.
pub const FAKTOR_GKG_KE_BERAS: f64 = 930.49 / 1_615.20;

/// Weeks in a year used to scale the weekly Susenas figure.
const MINGGU_PER_TAHUN: f64 = 365.0 / 7.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerkiraanBeras {
    pub tahun: i32,
    pub produksi_gkg_ton: f64,
    pub produksi_beras_ton: f64,
    pub konsumsi_kg_per_kapita_minggu: f64,
    pub penduduk: i64,
    pub tahun_penduduk: i32,
    pub konsumsi_rumah_tangga_ton: f64,
    /// Production divided by household consumption.
    pub rasio: f64,
    pub faktor_beras: f64,
}

/// `None` when an input is missing or cannot be a real measurement.
pub fn perkirakan_beras(
    tahun: i32,
    produksi_gkg_ton: f64,
    konsumsi_kg_per_kapita_minggu: f64,
    penduduk: i64,
    tahun_penduduk: i32,
) -> Option<PerkiraanBeras> {
    let sah = |v: f64| v.is_finite() && v > 0.0;
    if !sah(produksi_gkg_ton) || !sah(konsumsi_kg_per_kapita_minggu) || penduduk <= 0 {
        return None;
    }
    let produksi = produksi_gkg_ton * FAKTOR_GKG_KE_BERAS;
    let konsumsi = konsumsi_kg_per_kapita_minggu * MINGGU_PER_TAHUN * penduduk as f64 / 1_000.0;
    Some(PerkiraanBeras {
        tahun,
        produksi_gkg_ton,
        produksi_beras_ton: produksi.round(),
        konsumsi_kg_per_kapita_minggu,
        penduduk,
        tahun_penduduk,
        konsumsi_rumah_tangga_ton: konsumsi.round(),
        rasio: (produksi / konsumsi * 100.0).round() / 100.0,
        faktor_beras: (FAKTOR_GKG_KE_BERAS * 10_000.0).round() / 10_000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angka_aceh_2026() {
        let p = perkirakan_beras(2026, 1_515_669.0, 1.572, 5_274_871, 2020).expect("input lengkap");
        assert_eq!(p.faktor_beras, 0.5761);
        assert!((p.produksi_beras_ton - 873_151.0).abs() < 100.0, "{}", p.produksi_beras_ton);
        assert!((p.konsumsi_rumah_tangga_ton - 432_376.0).abs() < 100.0, "{}", p.konsumsi_rumah_tangga_ton);
        assert_eq!(p.rasio, 2.02);
    }

    #[test]
    fn tanpa_angka_nyata_tidak_ada_perkiraan() {
        assert!(perkirakan_beras(2026, 0.0, 1.5, 100, 2020).is_none());
        assert!(perkirakan_beras(2026, 10.0, f64::NAN, 100, 2020).is_none());
        assert!(perkirakan_beras(2026, 10.0, 1.5, 0, 2020).is_none());
    }
}
