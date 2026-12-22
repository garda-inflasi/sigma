//! Spatial autocorrelation of price pressure: global Moran's I with its z score under the normality assumption, and
//! local Moran's I (LISA) with the classification used on the map.

use serde::{Deserialize, Serialize};

/// Standardised pressure (or neighbour lag) from which a regency counts as high.
pub const AMBANG_Z: f64 = 0.5;

/// Sparse row-standardised weights: `w[i]` holds `(j, w_ij)`.
pub type Bobot = [Vec<(usize, f64)>];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoranGlobal {
    pub nilai: f64,
    /// `E[I] = -1 / (n - 1)`.
    pub harapan: f64,
    pub varians: f64,
    pub z: f64,
    /// Two-sided p value from the normal approximation.
    pub p: f64,
}

/// Global Moran's I. `None` with fewer than three regions, no weights, or no variation.
pub fn moran_global(x: &[f64], w: &Bobot) -> Option<MoranGlobal> {
    let n = x.len();
    if n < 3 || w.len() != n || x.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let nf = n as f64;
    let rata = x.iter().sum::<f64>() / nf;
    let d: Vec<f64> = x.iter().map(|v| v - rata).collect();
    let m2: f64 = d.iter().map(|v| v * v).sum();
    let mut padat = vec![vec![0.0; n]; n];
    for (i, baris) in w.iter().enumerate() {
        for &(j, wij) in baris {
            if j < n && wij.is_finite() {
                padat[i][j] += wij;
            }
        }
    }
    let s0: f64 = padat.iter().flatten().sum();
    if m2 <= 1e-12 || s0 <= 0.0 {
        return None;
    }
    let pembilang: f64 = (0..n)
        .map(|i| d[i] * (0..n).map(|j| padat[i][j] * d[j]).sum::<f64>())
        .sum();
    let nilai = nf / s0 * pembilang / m2;
    let harapan = -1.0 / (nf - 1.0);
    let s1: f64 = (0..n)
        .flat_map(|i| (0..n).map(move |j| (i, j)))
        .map(|(i, j)| (padat[i][j] + padat[j][i]).powi(2))
        .sum::<f64>()
        / 2.0;
    let s2: f64 = (0..n)
        .map(|i| {
            let baris: f64 = padat[i].iter().sum();
            let kolom: f64 = padat.iter().map(|r| r[i]).sum();
            (baris + kolom).powi(2)
        })
        .sum();
    let varians = (nf * nf * s1 - nf * s2 + 3.0 * s0 * s0) / ((nf * nf - 1.0) * s0 * s0) - harapan * harapan;
    let z = if varians > 0.0 {
        (nilai - harapan) / varians.sqrt()
    } else {
        0.0
    };
    let p = (2.0 * (1.0 - normal_cdf(z.abs()))).clamp(0.0, 1.0);
    Some(MoranGlobal {
        nilai,
        harapan,
        varians,
        z,
        p,
    })
}

/// Local Moran of one region: standardised value, the weighted mean of its neighbours, and `I_i = z_i · lag_i`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoranLokal {
    pub z: f64,
    pub lag_z: f64,
    pub nilai: f64,
}

/// LISA with `z = (x - mean) / sd` (population sd). The mean of the local values equals the global I when every row
/// sums to one. All zeros when the values do not vary.
pub fn moran_lokal(x: &[f64], w: &Bobot) -> Vec<MoranLokal> {
    let n = x.len();
    if n == 0 {
        return Vec::new();
    }
    let nf = n as f64;
    let rata = x.iter().sum::<f64>() / nf;
    let sd = (x.iter().map(|v| (v - rata).powi(2)).sum::<f64>() / nf).sqrt();
    let z: Vec<f64> = if sd.is_finite() && sd > 1e-12 {
        x.iter().map(|v| (v - rata) / sd).collect()
    } else {
        vec![0.0; n]
    };
    (0..n)
        .map(|i| {
            let lag: f64 = w
                .get(i)
                .into_iter()
                .flatten()
                .filter(|(j, _)| *j < n)
                .map(|&(j, wij)| wij * z[j])
                .sum();
            MoranLokal {
                z: z[i],
                lag_z: lag,
                nilai: z[i] * lag,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum KategoriSpasial {
    /// High pressure that is at least as high as its neighbours': where the pressure starts.
    Epicenter,
    /// Neighbours press harder than the region itself: pressure spills over into it.
    TerdampakRambatan,
    /// Low pressure with a supply surplus: can buffer its neighbours.
    PenyanggaSurplus,
    Netral,
}

/// Classification from the standardised pressure, its spatial lag and the supply balance.
pub fn kategori(z: f64, lag_z: f64, surplus: bool) -> KategoriSpasial {
    if z >= AMBANG_Z && z >= lag_z {
        KategoriSpasial::Epicenter
    } else if surplus && z < AMBANG_Z {
        KategoriSpasial::PenyanggaSurplus
    } else if lag_z >= AMBANG_Z && lag_z > z {
        KategoriSpasial::TerdampakRambatan
    } else {
        KategoriSpasial::Netral
    }
}

/// Plain-language reading of the global statistic at the 5% level.
pub fn interpretasi(m: Option<&MoranGlobal>) -> String {
    match m {
        None => "Tekanan harga antar kab/kota tidak bervariasi atau graf tetangga kosong; Moran's I tidak dapat dihitung.".into(),
        Some(m) if m.p < 0.05 && m.nilai > m.harapan => format!(
            "Pengelompokan spasial signifikan (I = {:.3}, p ≈ {:.3}): daerah bertekanan tinggi cenderung bertetangga, sehingga tekanan berisiko merambat.",
            m.nilai, m.p
        ),
        Some(m) if m.p < 0.05 => format!(
            "Pola menyebar signifikan (I = {:.3}, p ≈ {:.3}): daerah bertekanan tinggi bersebelahan dengan daerah bertekanan rendah, peluang pemerataan antar-tetangga besar.",
            m.nilai, m.p
        ),
        Some(m) => format!(
            "Tidak ada pola spasial yang signifikan (I = {:.3}, p ≈ {:.3}); tekanan harga tersebar acak antar kab/kota.",
            m.nilai, m.p
        ),
    }
}

/// Standard normal CDF through `erf` (Abramowitz & Stegun 7.1.26, absolute error below 1.5e-7).
pub fn normal_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2))
}

fn erf(x: f64) -> f64 {
    let tanda = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * x);
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t
            + 0.254_829_592)
            * t
            * (-x * x).exp();
    tanda * y
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Path 0–1–2–3 with binary contiguity, row-standardised.
    fn garis() -> Vec<Vec<(usize, f64)>> {
        vec![
            vec![(1, 1.0)],
            vec![(0, 0.5), (2, 0.5)],
            vec![(1, 0.5), (3, 0.5)],
            vec![(2, 1.0)],
        ]
    }

    fn dekat(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn moran_global_cocok_dengan_hitungan_tangan() {
        // x = 1..4: d = (-1.5, -0.5, 0.5, 1.5), Σd² = 5, Σ d_i·lag_i = 2, S0 = 4 → I = 0.4.
        // S1 = 5.5, S2 = 17 → Var = (16·5.5 − 4·17 + 3·16) / (15·16) − 1/9 = 0.172222…
        let m = moran_global(&[1.0, 2.0, 3.0, 4.0], &garis()).unwrap();
        assert!(dekat(m.nilai, 0.4, 1e-12));
        assert!(dekat(m.harapan, -1.0 / 3.0, 1e-12));
        assert!(dekat(m.varians, 68.0 / 240.0 - 1.0 / 9.0, 1e-12));
        assert!(dekat(
            m.z,
            (0.4 + 1.0 / 3.0) / (68.0f64 / 240.0 - 1.0 / 9.0).sqrt(),
            1e-12
        ));
        assert!(dekat(m.z, 1.767_08, 1e-4));
        assert!(dekat(m.p, 0.077_2, 1e-3), "p = {}", m.p);
    }

    #[test]
    fn moran_global_negatif_untuk_pola_papan_catur_dan_kosong_tanpa_variasi() {
        let m = moran_global(&[1.0, -1.0, 1.0, -1.0], &garis()).unwrap();
        // Every neighbour has the opposite sign: Σ d_i·lag_i = −4, Σd² = 4 → I = −1.
        assert!(dekat(m.nilai, -1.0, 1e-12) && m.z < 0.0);
        assert!(moran_global(&[2.0, 2.0, 2.0, 2.0], &garis()).is_none());
        assert!(moran_global(&[1.0, 2.0], &[vec![(1, 1.0)], vec![(0, 1.0)]]).is_none());
        assert!(interpretasi(None).contains("tidak dapat dihitung"));
        // z ≈ −1.61, p ≈ 0.108: not significant at 5%.
        assert!(dekat(m.p, 0.108, 2e-3), "p = {}", m.p);
        assert!(interpretasi(Some(&m)).starts_with("Tidak ada pola"));
    }

    #[test]
    fn moran_lokal_rata_ratanya_sama_dengan_global() {
        let x = [1.0, 2.0, 3.0, 4.0];
        let l = moran_lokal(&x, &garis());
        // sd = √1.25; z = (−1.342, −0.447, 0.447, 1.342); lag = (−0.447, −0.447, 0.447, 0.447); I_i = 0.6, 0.2, 0.2, 0.6.
        let ii: Vec<f64> = l.iter().map(|m| m.nilai).collect();
        for (a, b) in ii.iter().zip([0.6, 0.2, 0.2, 0.6]) {
            assert!(dekat(*a, b, 1e-12), "{ii:?}");
        }
        assert!(
            dekat(l[3].z, 1.5 / 1.25f64.sqrt(), 1e-12) && dekat(l[0].lag_z, -0.5 / 1.25f64.sqrt(), 1e-12)
        );
        let global = moran_global(&x, &garis()).unwrap().nilai;
        assert!(dekat(ii.iter().sum::<f64>() / 4.0, global, 1e-12));
        assert!(
            moran_lokal(&[3.0, 3.0], &[vec![(1, 1.0)], vec![(0, 1.0)]])
                .iter()
                .all(|m| m.z == 0.0 && m.nilai == 0.0)
        );
    }

    #[test]
    fn kategori_mengikuti_z_lag_dan_neraca() {
        let l = moran_lokal(&[1.0, 2.0, 3.0, 4.0], &garis());
        assert_eq!(kategori(l[3].z, l[3].lag_z, false), KategoriSpasial::Epicenter);
        assert_eq!(kategori(0.2, 0.9, false), KategoriSpasial::TerdampakRambatan);
        assert_eq!(kategori(0.8, 1.2, false), KategoriSpasial::TerdampakRambatan);
        assert_eq!(kategori(-1.0, -0.2, true), KategoriSpasial::PenyanggaSurplus);
        // A surplus region next to hot spots buffers them rather than suffering the spillover.
        assert_eq!(kategori(0.2, 0.9, true), KategoriSpasial::PenyanggaSurplus);
        assert_eq!(kategori(-1.0, 0.1, false), KategoriSpasial::Netral);
        assert_eq!(
            serde_json::to_value(KategoriSpasial::TerdampakRambatan).unwrap(),
            "TERDAMPAK_RAMBATAN"
        );
    }

    #[test]
    fn cdf_normal_akurat() {
        assert!(dekat(normal_cdf(0.0), 0.5, 1e-7));
        assert!(dekat(normal_cdf(1.959_964), 0.975, 1e-6));
        assert!(dekat(normal_cdf(-1.0), 0.158_655_3, 1e-6));
    }
}
