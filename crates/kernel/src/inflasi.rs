//! Inflation rates from the consumer price index, the way BPS computes them.
//!
//! BPS publishes a rate as the ratio of two index values, rounded to two decimals. Chaining the published monthly
//! rates gives nearly the same figure (at most 0.03 points off over a year, because each month is already rounded), so
//! it is only the fallback for months whose index is not available on one base year.

/// Two decimals, halves away from zero, as BPS prints a rate.
pub fn bulat_persen(v: f64) -> f64 {
    let kecil = 1e-7_f64.copysign(v);
    // `+ 0.0` turns a negative zero into zero.
    (v * 100.0 + kecil).round() / 100.0 + 0.0
}

/// Change (%) from index `dasar` to index `kini`; both must be on the same base year.
pub fn laju_ihk(kini: f64, dasar: f64) -> Option<f64> {
    (kini.is_finite() && dasar.is_finite() && kini > 0.0 && dasar > 0.0)
        .then(|| bulat_persen((kini / dasar - 1.0) * 100.0))
}

/// Change (%) over consecutive months from their monthly rates; `None` when a month is missing.
pub fn rantai_bulanan(laju: impl IntoIterator<Item = Option<f64>>) -> Option<f64> {
    let mut ada = false;
    let mut faktor = 1.0;
    for l in laju {
        faktor *= 1.0 + l.filter(|v| v.is_finite())? / 100.0;
        ada = true;
    }
    ada.then(|| bulat_persen((faktor - 1.0) * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_ratio_gives_the_published_rates() {
        // Banda Aceh: index October 2025, December 2025 and October 2026; BPS published 4.34 (y-on-y) and 1.76 (y-to-d).
        assert_eq!(laju_ihk(114.89, 110.11), Some(4.34));
        assert_eq!(laju_ihk(114.89, 112.90), Some(1.76));
        assert_eq!(laju_ihk(114.55, 114.89), Some(-0.30));
        assert_eq!(laju_ihk(100.0, 0.0), None);
        assert_eq!(laju_ihk(f64::NAN, 100.0), None);
        assert!(bulat_persen(-0.001).is_sign_positive());
    }

    #[test]
    fn chained_months_reproduce_the_annual_column() {
        // Lhokseumawe 2019: the twelve monthly rates and the BPS column "Tahunan" (1.20).
        let l = [
            0.14, -0.68, -0.45, 0.64, 0.86, 0.3, 0.22, -0.54, -0.42, 0.53, 0.02, 0.6,
        ];
        let tahun = rantai_bulanan(l.into_iter().map(Some)).unwrap();
        assert!((tahun - 1.20).abs() <= 0.03, "{tahun}");
        assert_eq!(rantai_bulanan([Some(1.0), None]), None);
        assert_eq!(rantai_bulanan([]), None);
    }
}
