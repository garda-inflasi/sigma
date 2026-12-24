//! Nowcast of the monthly inflation (m-to-m) of the five BPS inflation cities of Aceh from daily food prices.
//!
//! A ridge regression pooled over the cities, on three figures of a month: how much the food basket moved in the city,
//! how much it moved on average over the cities, and the latter one month earlier (food that rose last month tends to
//! give some of it back). It is refitted on every run, so it learns from each BPS release. Months BPS has published
//! are never predicted.
//!
//! The error reported next to a forecast comes from replaying the past: every month is predicted from the months before
//! it, with the prices known on the same day of the month as today.

use std::collections::BTreeMap;

use chrono::{Datelike, Months, NaiveDate};
use kernel::inflasi::bulat_persen;
use serde::{Deserialize, Serialize};

/// BPS inflation cities of Aceh.
pub const KOTA: [&str; 5] = ["1106", "1107", "1114", "1171", "1174"];
pub const PROVINSI: &str = "11";
pub const MODEL: &str = "ridge-harga-pangan-v1";

/// Price changes above this (log points) are a change of product or unit, not a price movement.
const BATAS_PERUBAHAN: f64 = 0.6;
/// Learning target is cut at this many percent: floods and tariff changes are not explained by food prices.
const BATAS_TARGET: f64 = 1.5;
const LAMBDA: f64 = 3.0;
/// Changes are used in units of 10 percent, so the penalty weighs on coefficients of ordinary size.
const SKALA: f64 = 10.0;
const MIN_HARI_ACUAN: u32 = 5;
/// Months learned from before the first replayed month.
const MIN_BULAN_LATIH: i32 = 12;
/// Share of replayed errors inside the published range.
const TINGKAT_RENTANG: f64 = 0.8;
const N: usize = 4;

/// Months counted from year 0.
pub fn indeks_bulan(d: NaiveDate) -> i32 {
    d.year() * 12 + d.month0() as i32
}

pub fn awal_bulan(indeks: i32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(indeks.div_euclid(12), indeks.rem_euclid(12) as u32 + 1, 1)
}

pub fn jumlah_hari(indeks: i32) -> u32 {
    awal_bulan(indeks)
        .and_then(|d| d.checked_add_months(Months::new(1)))
        .and_then(|d| d.pred_opt())
        .map_or(30, |d| d.day())
}

/// Log prices of one commodity in one city and month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HargaBulan {
    /// Mean over the whole month, and its number of days.
    pub penuh: f64,
    pub n_penuh: u32,
    /// Mean up to the cut-off day, and the last price then; `None` when the month had none yet.
    pub sebagian: Option<(f64, f64)>,
}

/// `(city, commodity, month)`.
pub type KunciHarga = (String, String, i32);

#[derive(Debug, Clone, Default)]
pub struct DataInflasi {
    /// Published monthly rates per `(city, month)`.
    pub mtm: BTreeMap<(String, i32), f64>,
    pub harga: BTreeMap<KunciHarga, HargaBulan>,
    /// Mean log price the ML cycle expects for the rest of the current month, per `(city, commodity)`.
    pub proyeksi: BTreeMap<(String, String), f64>,
    /// Day of the month up to which the current month has prices.
    pub hari_batas: u32,
}

/// Movement of one commodity, shown as what drives a forecast.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Faktor {
    pub komoditas_kode: String,
    pub perubahan_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Akurasi {
    /// Mean absolute error in percentage points, of the model and of guessing the historical mean.
    pub galat: f64,
    pub galat_dasar: f64,
    /// Share (%) of months whose sign was right.
    pub arah_benar_pct: f64,
    pub jumlah_uji: usize,
    pub hari_batas: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Prediksi {
    pub wilayah_kode: String,
    pub bulan: i32,
    pub mtm: f64,
    pub bawah: f64,
    pub atas: f64,
    pub faktor: Vec<Faktor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lihat {
    /// The month as it ended.
    Penuh,
    /// As known on the cut-off day: the last price stands for the rest of the month.
    SampaiBatas,
    /// As `SampaiBatas`, with the ML price forecast for the rest of the month.
    DenganProyeksi,
}

/// Food movements per city and month, computed once per view.
struct Fitur {
    kota: BTreeMap<(usize, i32), f64>,
    rata: BTreeMap<i32, f64>,
}

impl DataInflasi {
    /// Log change of a commodity against the month before.
    fn perubahan(&self, kota: &str, komoditas: &str, bulan: i32, lihat: Lihat) -> Option<f64> {
        let ambil = |b: i32| self.harga.get(&(kota.to_string(), komoditas.to_string(), b));
        let acuan = ambil(bulan - 1).filter(|h| h.n_penuh >= MIN_HARI_ACUAN)?.penuh;
        let kini = ambil(bulan)?;
        let nilai = if lihat == Lihat::Penuh {
            kini.penuh
        } else {
            let (rata, terakhir) = kini.sebagian?;
            let sisa = if lihat == Lihat::DenganProyeksi {
                self.proyeksi
                    .get(&(kota.to_string(), komoditas.to_string()))
                    .copied()
                    .unwrap_or(terakhir)
            } else {
                terakhir
            };
            let hari = f64::from(jumlah_hari(bulan));
            let terisi = f64::from(self.hari_batas).min(hari);
            (rata * terisi + sisa * (hari - terisi)) / hari
        };
        Some((nilai - acuan).clamp(-BATAS_PERUBAHAN, BATAS_PERUBAHAN))
    }

    fn komoditas(&self) -> Vec<&str> {
        let mut k: Vec<&str> = self.harga.keys().map(|(_, k, _)| k.as_str()).collect();
        k.sort_unstable();
        k.dedup();
        k
    }

    fn fitur(&self, bulan: impl Iterator<Item = i32>, lihat: Lihat) -> Fitur {
        let komoditas = self.komoditas();
        let mut f = Fitur {
            kota: BTreeMap::new(),
            rata: BTreeMap::new(),
        };
        for b in bulan {
            let mut ada = Vec::new();
            for (i, kota) in KOTA.iter().enumerate() {
                let v: Vec<f64> = komoditas
                    .iter()
                    .filter_map(|k| self.perubahan(kota, k, b, lihat))
                    .collect();
                if !v.is_empty() {
                    let r = rata_rata(&v) * SKALA;
                    f.kota.insert((i, b), r);
                    ada.push(r);
                }
            }
            if !ada.is_empty() {
                f.rata.insert(b, rata_rata(&ada));
            }
        }
        f
    }

    fn bulan_harga(&self) -> Option<(i32, i32)> {
        let b = || self.harga.keys().map(|(.., b)| *b);
        Some((b().min()?, b().max()?))
    }
}

fn rata_rata(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

/// Row of the regression for `kota` (`None` = the province) in `bulan`; `None` without prices in that month.
fn baris(kini: &Fitur, penuh: &Fitur, kota: Option<usize>, bulan: i32) -> Option<[f64; N]> {
    let rata = *kini.rata.get(&bulan)?;
    let sendiri = kota
        .and_then(|i| kini.kota.get(&(i, bulan)).copied())
        .unwrap_or(rata);
    Some([
        1.0,
        sendiri,
        rata,
        penuh.rata.get(&(bulan - 1)).copied().unwrap_or(0.0),
    ])
}

fn nilai(koef: &[f64; N], x: &[f64; N]) -> f64 {
    koef.iter().zip(x).map(|(a, b)| a * b).sum()
}

/// Ridge regression with an unpenalised intercept, by Gaussian elimination on the normal equations.
fn latih(data: &[([f64; N], f64)]) -> Option<[f64; N]> {
    let mut a = [[0.0; N + 1]; N];
    for (x, y) in data {
        for i in 0..N {
            for j in 0..N {
                a[i][j] += x[i] * x[j];
            }
            a[i][N] += x[i] * y.clamp(-BATAS_TARGET, BATAS_TARGET);
        }
    }
    for (i, r) in a.iter_mut().enumerate().skip(1) {
        r[i] += LAMBDA;
    }
    for i in 0..N {
        let p = (i..N).max_by(|&r, &s| a[r][i].abs().total_cmp(&a[s][i].abs()))?;
        a.swap(i, p);
        let poros = a[i];
        if poros[i].abs() < 1e-9 {
            return None;
        }
        for (r, b) in a.iter_mut().enumerate() {
            if r != i {
                let f = b[i] / poros[i];
                b.iter_mut().zip(poros).for_each(|(v, p)| *v -= f * p);
            }
        }
    }
    let mut koef = [0.0; N];
    for (i, k) in koef.iter_mut().enumerate() {
        *k = a[i][N] / a[i][i];
    }
    koef.iter().all(|k| k.is_finite()).then_some(koef)
}

/// Rows of the published months in `dari..sebelum`.
fn contoh(data: &DataInflasi, penuh: &Fitur, dari: i32, sebelum: i32) -> Vec<([f64; N], f64)> {
    let mut out = Vec::new();
    for (i, kota) in KOTA.iter().enumerate() {
        for b in dari..sebelum {
            if let (Some(y), Some(x)) = (
                data.mtm.get(&((*kota).to_string(), b)),
                baris(penuh, penuh, Some(i), b),
            ) {
                out.push((x, *y));
            }
        }
    }
    out
}

/// Forecasts of the five cities and the province for `target`, with the replayed accuracy.
///
/// `None` when there are not enough published months with prices to learn from and to test on, or no price at all in
/// `target` yet.
pub fn prediksi(data: &DataInflasi, target: i32) -> Option<(Vec<Prediksi>, Akurasi)> {
    let (awal, akhir) = data.bulan_harga()?;
    let dari = awal + 1;
    let penuh = data.fitur(dari..=akhir, Lihat::Penuh);
    let batas = data.fitur(dari..target, Lihat::SampaiBatas);

    let (mut galat, mut dasar, mut arah) = (Vec::new(), Vec::new(), 0usize);
    for b in dari + MIN_BULAN_LATIH..target {
        let latihan = contoh(data, &penuh, dari, b);
        let Some(koef) = latih(&latihan) else { continue };
        let rerata = rata_rata(&latihan.iter().map(|(_, y)| *y).collect::<Vec<_>>());
        for (i, kota) in KOTA.iter().enumerate() {
            let (Some(y), Some(x)) = (
                data.mtm.get(&((*kota).to_string(), b)),
                baris(&batas, &penuh, Some(i), b),
            ) else {
                continue;
            };
            let p = nilai(&koef, &x);
            galat.push((p - y).abs());
            dasar.push((rerata - y).abs());
            arah += usize::from((p > 0.0) == (*y > 0.0));
        }
    }
    if galat.len() < KOTA.len() * 3 {
        return None;
    }
    let akurasi = Akurasi {
        galat: bulat_persen(rata_rata(&galat)),
        galat_dasar: bulat_persen(rata_rata(&dasar)),
        arah_benar_pct: (arah as f64 / galat.len() as f64 * 100.0).round(),
        jumlah_uji: galat.len(),
        hari_batas: data.hari_batas,
    };
    galat.sort_by(f64::total_cmp);
    let lebar = galat[((galat.len() as f64 * TINGKAT_RENTANG).ceil() as usize).clamp(1, galat.len()) - 1];

    let koef = latih(&contoh(data, &penuh, dari, target))?;
    let kini = data.fitur(std::iter::once(target), Lihat::DenganProyeksi);
    let komoditas = data.komoditas();
    let hasil = KOTA
        .iter()
        .enumerate()
        .map(|(i, k)| (Some(i), *k))
        .chain([(None, PROVINSI)])
        .filter_map(|(i, kode)| {
            let mtm = nilai(&koef, &baris(&kini, &penuh, i, target)?);
            let mut faktor: Vec<Faktor> = komoditas
                .iter()
                .filter_map(|k| {
                    let v: Vec<f64> = KOTA
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| i.is_none_or(|i| i == *j))
                        .filter_map(|(_, kota)| data.perubahan(kota, k, target, Lihat::DenganProyeksi))
                        .collect();
                    (!v.is_empty()).then(|| Faktor {
                        komoditas_kode: (*k).to_string(),
                        perubahan_pct: (rata_rata(&v).exp_m1() * 1000.0).round() / 10.0,
                    })
                })
                .collect();
            faktor.sort_by(|a, b| b.perubahan_pct.abs().total_cmp(&a.perubahan_pct.abs()));
            Some(Prediksi {
                wilayah_kode: kode.to_string(),
                bulan: target,
                mtm: bulat_persen(mtm),
                bawah: bulat_persen(mtm - lebar),
                atas: bulat_persen(mtm + lebar),
                faktor,
            })
        })
        .collect::<Vec<_>>();
    (!hasil.is_empty()).then_some((hasil, akurasi))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JAN24: i32 = 2024 * 12;

    /// Prices that move by a known pattern; inflation is 0.2 plus 5 points per 100 percent of price change.
    fn data(target: i32) -> DataInflasi {
        let mut d = DataInflasi {
            hari_batas: 20,
            ..Default::default()
        };
        for (i, kota) in KOTA.iter().enumerate() {
            let mut tingkat = 10.0;
            for b in JAN24..=target {
                let gerak = 0.05 * ((b * 7 + i as i32 * 3) % 9 - 4) as f64 / 4.0;
                if b > JAN24 {
                    tingkat += gerak;
                    if b < target {
                        d.mtm.insert(((*kota).into(), b), 0.2 + 5.0 * gerak);
                    }
                }
                for k in ["BWM", "TLR"] {
                    d.harga.insert(
                        ((*kota).into(), k.into(), b),
                        HargaBulan {
                            penuh: tingkat,
                            n_penuh: 20,
                            sebagian: Some((tingkat, tingkat)),
                        },
                    );
                }
            }
        }
        d
    }

    #[test]
    fn learns_the_link_between_prices_and_inflation() {
        let target = JAN24 + 30;
        let d = data(target);
        let (hasil, akurasi) = prediksi(&d, target).unwrap();
        assert_eq!(hasil.len(), 6);
        assert!(akurasi.galat < akurasi.galat_dasar, "{akurasi:?}");
        assert_eq!(akurasi.jumlah_uji, 17 * 5);
        for p in &hasil {
            assert!(p.bawah <= p.mtm && p.mtm <= p.atas, "{p:?}");
            assert_eq!(p.faktor.len(), 2);
        }
    }

    #[test]
    fn published_figures_of_the_target_or_later_are_never_used() {
        let target = JAN24 + 30;
        let mut d = data(target);
        let sebelum = prediksi(&d, target).unwrap();
        for kota in KOTA {
            d.mtm.insert((kota.into(), target), 9.0);
            d.mtm.insert((kota.into(), target + 1), 9.0);
        }
        assert_eq!(prediksi(&d, target).unwrap(), sebelum);
    }

    #[test]
    fn price_forecast_fills_only_the_days_left() {
        let target = JAN24 + 30;
        let mut d = data(target);
        let dasar = prediksi(&d, target).unwrap().0[0].mtm;
        let tinggi = d.harga[&("1106".into(), "BWM".into(), target)].penuh + 0.5;
        for k in ["BWM", "TLR"] {
            d.proyeksi.insert(("1106".into(), k.into()), tinggi);
        }
        assert!(prediksi(&d, target).unwrap().0[0].mtm > dasar);
        // A month that is complete leaves nothing to fill.
        d.hari_batas = 31;
        assert_eq!(prediksi(&d, target).unwrap().0[0].mtm, dasar);
    }

    #[test]
    fn too_little_history_or_no_prices_gives_no_forecast() {
        assert!(prediksi(&DataInflasi::default(), JAN24).is_none());
        assert!(prediksi(&data(JAN24 + 10), JAN24 + 10).is_none());
        let d = data(JAN24 + 30);
        assert!(prediksi(&d, JAN24 + 32).is_none());
    }

    #[test]
    fn months_convert_both_ways() {
        let d = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        assert_eq!(awal_bulan(indeks_bulan(d)), NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(
            (jumlah_hari(2024 * 12 + 1), jumlah_hari(2026 * 12 + 11)),
            (29, 31)
        );
    }
}
