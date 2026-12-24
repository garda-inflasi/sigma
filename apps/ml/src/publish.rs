//! Forecast path, prediction interval and the checks a forecast passes before it is published.

use chrono::{NaiveDate, TimeDelta};
use ml_domain::constants::INFERENCE_Z_80;
use ml_domain::entities::QuantilePoint;
use serde_json::{Value, json};

use ml_features::panel::CommodityPanel;

use crate::backtest::{EvalPoint, HORIZONS, MAX_HORIZON};

/// A series whose last real observation is older than this many days before the cycle date is not published.
pub const MAX_CUTOFF_AGE_DAYS: i64 = 7;
pub const P50_MIN_RATIO: f64 = 0.5;
pub const P50_MAX_RATIO: f64 = 2.0;
/// Largest day-to-day move of the median path in log price (≈ 16%).
pub const MAX_DAILY_LOG_JUMP: f64 = 0.15;
/// Smallest interval half-width in log price per √day, so a flat history still shows uncertainty.
const MIN_SIGMA_PER_SQRT_DAY: f64 = 0.002;
const MIN_ERRORS: usize = 3;

/// `{kode, pesan}` warning stored in `peringatan`.
pub fn peringatan(kode: &str, pesan: impl Into<String>) -> Value {
    json!({ "kode": kode, "pesan": pesan.into() })
}

/// Linear interpolation of log returns between `(0, 0)` and the given anchors, for steps 1..=30.
pub fn path_from_anchors(last_log: f64, anchors: &[(usize, f64)]) -> Vec<f64> {
    let mut pts: Vec<(usize, f64)> = vec![(0, 0.0)];
    pts.extend(anchors.iter().copied().filter(|(h, r)| *h > 0 && r.is_finite()));
    pts.sort_by_key(|p| p.0);
    pts.dedup_by_key(|p| p.0);
    (1..=MAX_HORIZON)
        .map(|h| {
            let i = pts.partition_point(|p| p.0 < h);
            let r = match (pts.get(i.wrapping_sub(1)), pts.get(i)) {
                (_, Some(b)) if b.0 == h => b.1,
                (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (h - a.0) as f64 / (b.0 - a.0) as f64,
                (Some(a), None) => a.1,
                _ => 0.0,
            };
            last_log + r
        })
        .collect()
}

/// Root mean square of log errors per horizon (7/14/30), when there are enough points.
pub fn error_sigma(points: &[&EvalPoint]) -> Vec<(usize, f64)> {
    let mut by_h: std::collections::BTreeMap<usize, (f64, usize)> = std::collections::BTreeMap::new();
    for p in points {
        let e = by_h.entry(p.h).or_insert((0.0, 0));
        e.0 += (p.pred_log - p.actual_log).powi(2);
        e.1 += 1;
    }
    by_h.into_iter()
        .filter(|(_, (_, n))| *n >= MIN_ERRORS)
        .map(|(h, (s, n))| (h, (s / n as f64).sqrt()))
        .collect()
}

/// Interval half-width (log, before the z factor) for steps 1..=30: own errors first, then the commodity's,
/// then daily volatility × √h; never shrinking with the horizon.
pub fn sigma_path(own: &[(usize, f64)], pooled: &[(usize, f64)], daily_vol: Option<f64>) -> Vec<f64> {
    let pick = |h: usize| {
        own.iter()
            .chain(pooled)
            .find(|(k, _)| *k == h)
            .map(|(_, s)| *s)
            .or_else(|| daily_vol.map(|v| v * (h as f64).sqrt()))
    };
    let anchors: Vec<(usize, f64)> = [7, 14, 30]
        .into_iter()
        .filter_map(|h| Some((h, pick(h)?)))
        .collect();
    let mut out = Vec::with_capacity(MAX_HORIZON);
    let mut running = 0.0_f64;
    for h in 1..=MAX_HORIZON {
        let s = match anchors.first() {
            None => 0.0,
            Some(&(h0, s0)) if h <= h0 => s0 * (h as f64 / h0 as f64).sqrt(),
            _ => {
                let i = anchors.partition_point(|a| a.0 < h);
                match (anchors.get(i - 1), anchors.get(i)) {
                    (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (h - a.0) as f64 / (b.0 - a.0) as f64,
                    (Some(a), None) => a.1 * (h as f64 / a.0 as f64).sqrt(),
                    _ => 0.0,
                }
            }
        };
        running = running.max(s).max(MIN_SIGMA_PER_SQRT_DAY * (h as f64).sqrt());
        out.push(running);
    }
    out
}

/// Days of history the interval around a held price is measured on.
const BAND_WINDOW_DAYS: usize = 365;
const BAND_MIN_POINTS: usize = 20;

/// The 10% and 90% points of what prices really did over each horizon (`h`, log change).
pub type ChangeBand = Vec<(usize, f64, f64)>;

fn quantile(sorted: &[f64], q: f64) -> Option<f64> {
    let at = q * sorted.len().checked_sub(1)? as f64;
    let (lo, hi) = (*sorted.get(at.floor() as usize)?, *sorted.get(at.ceil() as usize)?);
    Some(lo + (hi - lo) * at.fract())
}

/// Observed changes of the given series over the year before day `end`; only targets seen by `end` count.
pub fn change_band(panel: &CommodityPanel, series: impl Iterator<Item = usize> + Clone, end: usize) -> ChangeBand {
    HORIZONS
        .iter()
        .filter_map(|&h| {
            let last = end.checked_sub(h)?;
            let from = (last + 1).saturating_sub(BAND_WINDOW_DAYS);
            let mut moves: Vec<f64> = series
                .clone()
                .flat_map(|s| (from..=last).filter_map(move |t| panel.target(s, t, h)))
                .collect();
            if moves.len() < BAND_MIN_POINTS {
                return None;
            }
            moves.sort_by(f64::total_cmp);
            Some((h, quantile(&moves, 0.1)?, quantile(&moves, 0.9)?))
        })
        .collect()
}

/// Half-widths below and above a held price for steps 1..=30: the mean of the series' own band and the commodity's.
/// `None` until the commodity has a year-window band.
pub fn band_widths(own: &ChangeBand, commodity: &ChangeBand) -> Option<(Vec<f64>, Vec<f64>)> {
    if commodity.is_empty() {
        return None;
    }
    let (mut below, mut above) = (Vec::new(), Vec::new());
    for &(h, lo, hi) in commodity {
        let (lo, hi) = own
            .iter()
            .find(|b| b.0 == h)
            .map_or((lo, hi), |b| (0.5 * (lo + b.1), 0.5 * (hi + b.2)));
        below.push((h, (-lo).max(0.0) / INFERENCE_Z_80));
        above.push((h, hi.max(0.0) / INFERENCE_Z_80));
    }
    let widths = |anchors: &[(usize, f64)]| {
        sigma_path(anchors, &[], None)
            .into_iter()
            .map(|s| s * INFERENCE_Z_80)
            .collect()
    };
    Some((widths(&below), widths(&above)))
}

/// Quantile path from a median log path and half-widths below/above (already including the z factor).
pub fn quantile_path(
    cutoff: NaiveDate,
    median_log: &[f64],
    below: &[f64],
    above: &[f64],
) -> Vec<QuantilePoint> {
    median_log
        .iter()
        .enumerate()
        .map(|(i, m)| QuantilePoint {
            horizon_days: (i + 1) as u32,
            target_date: cutoff + TimeDelta::days(i as i64 + 1),
            p10: (m - below.get(i).copied().unwrap_or(0.0)).exp(),
            p50: m.exp(),
            p90: (m + above.get(i).copied().unwrap_or(0.0)).exp(),
        })
        .collect()
}

/// Symmetric interval from `sigma_path`.
pub fn symmetric_path(cutoff: NaiveDate, median_log: &[f64], sigma: &[f64]) -> Vec<QuantilePoint> {
    let half: Vec<f64> = sigma.iter().map(|s| INFERENCE_Z_80 * s).collect();
    quantile_path(cutoff, median_log, &half, &half)
}

/// Why a path cannot be published.
#[derive(Debug, Clone, PartialEq)]
pub enum Rejection {
    NotPositive,
    OutOfRange { horizon: u32, ratio: f64 },
    Jump { horizon: u32, pct: f64 },
    Empty,
}

impl Rejection {
    pub fn pesan(&self) -> String {
        match self {
            Self::NotPositive => "nilai proyeksi tidak valid (non-finit atau ≤ 0)".into(),
            Self::OutOfRange { horizon, ratio } => {
                format!("proyeksi hari ke-{horizon} = {ratio:.2}× harga terakhir, di luar batas 0,5×–2×")
            }
            Self::Jump { horizon, pct } => format!("lonjakan {pct:+.1}% dalam sehari pada hari ke-{horizon}"),
            Self::Empty => "jalur proyeksi kosong".into(),
        }
    }
}

/// Check a path; fixes crossed intervals in place (returned as warnings) and rejects implausible values.
pub fn validate_path(path: &mut [QuantilePoint], last_price: f64) -> Result<Vec<Value>, Rejection> {
    if path.is_empty() {
        return Err(Rejection::Empty);
    }
    let mut prev = last_price.ln();
    let mut fixed = 0;
    for q in path.iter_mut() {
        if ![q.p10, q.p50, q.p90].iter().all(|v| v.is_finite() && *v > 0.0) || last_price <= 0.0 {
            return Err(Rejection::NotPositive);
        }
        let ratio = q.p50 / last_price;
        if !(P50_MIN_RATIO..=P50_MAX_RATIO).contains(&ratio) {
            return Err(Rejection::OutOfRange {
                horizon: q.horizon_days,
                ratio,
            });
        }
        let step = q.p50.ln() - prev;
        if step.abs() > MAX_DAILY_LOG_JUMP {
            return Err(Rejection::Jump {
                horizon: q.horizon_days,
                pct: step.exp_m1() * 100.0,
            });
        }
        prev = q.p50.ln();
        if q.p10 > q.p50 || q.p50 > q.p90 {
            *q = q.sorted();
            fixed += 1;
        }
    }
    Ok(if fixed > 0 {
        vec![peringatan(
            "INTERVAL_DIPERBAIKI",
            format!("{fixed} hari dengan interval terbalik diurutkan ulang"),
        )]
    } else {
        Vec::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 20).unwrap()
    }

    #[test]
    fn anchors_interpolate_in_log_return() {
        let p = path_from_anchors(0.0, &[(7, 0.07), (14, 0.07), (30, 0.23)]);
        assert_eq!(p.len(), 30);
        assert!((p[0] - 0.01).abs() < 1e-12);
        assert!((p[6] - 0.07).abs() < 1e-12);
        assert!((p[10] - 0.07).abs() < 1e-12);
        assert!((p[21] - 0.15).abs() < 1e-12);
        assert!((p[29] - 0.23).abs() < 1e-12);
    }

    #[test]
    fn sigma_prefers_own_errors_and_never_shrinks() {
        let s = sigma_path(&[(7, 0.04), (30, 0.02)], &[(14, 0.05)], Some(0.01));
        assert!((s[6] - 0.04).abs() < 1e-12);
        assert!((s[13] - 0.05).abs() < 1e-12, "pooled fills the missing anchor");
        assert!(s.windows(2).all(|w| w[1] >= w[0]));
        let vol = sigma_path(&[], &[], Some(0.01));
        assert!((vol[29] - 0.01 * 30f64.sqrt()).abs() < 1e-12);
        let floor = sigma_path(&[], &[], None);
        assert!(floor[0] > 0.0);
    }

    #[test]
    fn held_price_interval_follows_the_changes_seen_before() {
        assert_eq!(quantile(&[0.0, 1.0, 2.0, 3.0, 4.0], 0.1), Some(0.4));
        assert_eq!(quantile(&[], 0.1), None);
        // Rises are larger than falls in the commodity; this series moved half as much.
        let commodity = vec![(7, -0.04, 0.10), (14, -0.06, 0.16), (30, -0.08, 0.24)];
        let own = vec![(7, -0.02, 0.05), (14, -0.03, 0.08), (30, -0.04, 0.12)];
        let (below, above) = band_widths(&own, &commodity).unwrap();
        assert!((below[6] - 0.03).abs() < 1e-12 && (above[6] - 0.075).abs() < 1e-12);
        assert!((above[29] - 0.18).abs() < 1e-12);
        assert!(above.windows(2).all(|w| w[1] >= w[0]));
        // Without own history the commodity's band is used; without any, the caller falls back to model errors.
        assert!((band_widths(&vec![], &commodity).unwrap().1[29] - 0.24).abs() < 1e-12);
        assert!(band_widths(&own, &vec![]).is_none());
        // A price that never moved still gets a visible interval.
        let (flat, _) = band_widths(&vec![], &vec![(7, 0.0, 0.0), (30, 0.0, 0.0)]).unwrap();
        assert!(flat[0] > 0.0);
    }

    #[test]
    fn validation_rejects_implausible_paths_and_fixes_crossed_intervals() {
        let flat: Vec<f64> = vec![100.0_f64.ln(); 30];
        let mut ok = symmetric_path(day(), &flat, &[0.01; 30]);
        ok[3].p10 = 120.0; // crossed
        let warn = validate_path(&mut ok, 100.0).unwrap();
        assert_eq!(warn[0]["kode"], "INTERVAL_DIPERBAIKI");
        assert!(ok[3].p10 <= ok[3].p50 && ok[3].p50 <= ok[3].p90);

        let mut far = symmetric_path(day(), &vec![300.0_f64.ln(); 30], &[0.01; 30]);
        assert!(validate_path(&mut far, 290.0).is_ok());
        assert!(matches!(
            validate_path(&mut far, 100.0),
            Err(Rejection::OutOfRange { .. }) | Err(Rejection::Jump { .. })
        ));

        let mut jumpy: Vec<f64> = flat.clone();
        jumpy[10] = 130.0_f64.ln();
        let mut jumpy = symmetric_path(day(), &jumpy, &[0.01; 30]);
        assert!(matches!(
            validate_path(&mut jumpy, 100.0),
            Err(Rejection::Jump { horizon: 11, .. })
        ));

        let mut bad = symmetric_path(day(), &flat, &[0.01; 30]);
        bad[0].p50 = f64::NAN;
        assert_eq!(validate_path(&mut bad, 100.0), Err(Rejection::NotPositive));
        assert_eq!(validate_path(&mut [], 100.0), Err(Rejection::Empty));
    }
}
