//! Domain entities modeling price series, forecasts, clusters, risk signals, and XAI.
//!
//! Pure structs mirroring `apps/ml/src/garda_ml/domain/entities.py` without dataframe/DB dependencies.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enums::{ContributionUnit, CycleStatus, FactorGroup, ModelFamily, SeverityLevel, SourceStatus};

/// Regularized daily price series for a single commodity x regency pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceSeries {
    pub commodity_code: String,
    pub regency_code: String,
    pub dates: Vec<NaiveDate>,
    pub log_prices: Vec<f64>,
    pub is_original: Vec<bool>,
    pub weights: Vec<f64>,
    pub ages: Vec<f64>,
    pub unit: String,
    pub source_code: String,
}

impl PriceSeries {
    pub fn valid_point_count(&self) -> usize {
        self.is_original.iter().filter(|&&v| v).count()
    }

    pub fn last_original_idx(&self) -> Option<usize> {
        self.is_original.iter().rposition(|&v| v)
    }

    pub fn latest_age_days(&self) -> Option<usize> {
        let last = self.last_original_idx()?;
        Some(self.is_original.len().saturating_sub(1 + last))
    }

    pub fn latest_price(&self) -> Option<f64> {
        let last = self.last_original_idx()?;
        Some(self.log_prices.get(last)?.exp())
    }

    pub fn latest_date(&self) -> Option<NaiveDate> {
        let last = self.last_original_idx()?;
        self.dates.get(last).copied()
    }

    /// Observed prices within the last `days` days up to the latest observation, oldest first.
    /// Forward-filled days are left out: they were never measured.
    pub fn recent_observations(&self, days: usize) -> Vec<ObservedPrice> {
        let Some(last) = self.last_original_idx() else {
            return Vec::new();
        };
        (last.saturating_sub(days)..=last)
            .filter(|&i| self.is_original[i])
            .filter_map(|i| {
                Some(ObservedPrice {
                    tanggal: *self.dates.get(i)?,
                    harga: self.log_prices.get(i)?.exp(),
                })
            })
            .collect()
    }
}

/// One horizon quantile triplet (P10 <= P50 <= P90) expressed in IDR.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QuantilePoint {
    pub horizon_days: u32,
    pub target_date: NaiveDate,
    pub p10: f64,
    pub p50: f64,
    pub p90: f64,
}

impl QuantilePoint {
    /// Enforce monotonic quantile ordering (`p10 <= p50 <= p90`).
    pub fn sorted(mut self) -> Self {
        let mut vals = [self.p10, self.p50, self.p90];
        vals.sort_by(|a, b| a.total_cmp(b));
        self.p10 = vals[0];
        self.p50 = vals[1];
        self.p90 = vals[2];
        self
    }
}

/// One observed (never forward-filled) daily price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObservedPrice {
    pub tanggal: NaiveDate,
    pub harga: f64,
}

/// Multi-horizon quantile forecast output for one commodity x regency pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForecastResult {
    pub commodity_code: String,
    pub regency_code: String,
    pub latest_price: f64,
    pub latest_date: NaiveDate,
    pub unit: String,
    pub model_name: ModelFamily,
    pub is_fallback: bool,
    pub reason: String,
    pub metrics: BTreeMap<String, Value>,
    pub quantiles: Vec<QuantilePoint>,
    pub candidate_count: Option<usize>,
    pub cluster_id: Option<u32>,
    /// Most recent observations, oldest first; absent in archives written before this field existed.
    #[serde(default)]
    pub history: Vec<ObservedPrice>,
    /// Daily path, model choice and evidence; empty in archives written before this field existed.
    #[serde(default)]
    pub detail: ForecastDetail,
}

/// Per-series output beyond the three published horizons (`ml_forecast_series` columns of migration 000147).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ForecastDetail {
    /// Last day with a real observation; horizon day 1 is the next day.
    pub cutoff_data: Option<NaiveDate>,
    /// Daily quantiles for horizon days 1..=30.
    pub path: Vec<QuantilePoint>,
    /// `FUSI` (official and field), `RESMI` (official only) or `ENTRI` (field only).
    pub sumber_harga: String,
    /// Champion and challengers with their out-of-sample scores.
    pub model_terpilih: Value,
    /// Observed prices of the last 90 days per origin.
    pub seri_sumber: Value,
    /// Evidence cards explaining the projected move.
    pub kartu_kendala: Value,
    /// Quality notes, `[{kode, pesan}]`.
    pub peringatan: Value,
}

/// K-Means vulnerability cluster profile per regency.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionCluster {
    pub regency_code: String,
    pub cluster_id: u32,
    pub centroid_distance: f64,
    pub volatility_score: f64,
    pub climate_exposure_score: f64,
    pub cluster_label: String,
}

/// Calibrated regional inflation/price-pressure prediction output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskPrediction {
    pub regency_code: String,
    pub target_type: String,
    pub probability: f64,
    pub pressure_score: Option<f64>,
    pub cycle_phase: Option<String>,
    pub label: Option<String>,
    pub is_eligible: bool,
    pub reason: String,
    pub payload: BTreeMap<String, Value>,
}

/// Early Warning System signal ready for PostgreSQL serving + S3 archive persistence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlertSignal {
    pub signal_key: String,
    pub severity: SeverityLevel,
    pub signal_type: String,
    pub commodity_code: Option<String>,
    pub regency_code: Option<String>,
    pub value: Option<f64>,
    pub threshold: Option<f64>,
    pub method: String,
    pub title: String,
    pub message: String,
    pub is_active: bool,
}

/// Single feature attribution entry inside a factor group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeatureContribution {
    pub nama: String,
    pub kontribusi: f64,
}

/// Aggregated policy factor attribution entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorAttribution {
    pub kelompok: FactorGroup,
    pub label: String,
    pub kontribusi: f64,
    pub arah: String,
    pub fitur: Vec<FeatureContribution>,
}

/// Unified XAI factor attribution payload across all model backends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct XaiExplanation {
    pub target: String,
    pub commodity_code: Option<String>,
    pub regency_code: String,
    pub method: String,
    pub contribution_unit: ContributionUnit,
    pub factors: Vec<FactorAttribution>,
    pub narrative: String,
    pub probability: Option<f64>,
    pub baseline_probability: Option<f64>,
}

/// Crawler run metadata persisted in PostgreSQL `crawl_runs` (raw files live in S3 Parquet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrawlRunMetadata {
    pub run_id: String,
    pub crawler: String,
    pub sumber: String,
    pub dataset: String,
    pub crawl_date: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: SourceStatus,
    pub new_rows: u64,
    pub carried_forward_rows: u64,
    pub last_available_date: Option<NaiveDate>,
    pub s3_prefix: String,
    pub schema_version: String,
    pub message: String,
    pub trigger: String,
}

/// Atomic training cycle header persisted in PostgreSQL `ml_training_cycles` & S3 `manifest.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CycleSummary {
    pub cycle_id: String,
    pub cycle_timestamp: DateTime<Utc>,
    pub data_cutoff: NaiveDate,
    pub duration_ms: Option<u64>,
    pub status: CycleStatus,
    pub message: String,
    pub code_version: String,
    pub target_inflasi: Option<String>,
    pub counts: BTreeMap<String, u64>,
    pub model_metrics: Value,
}

/// One official BPS indicator value as a cycle saw it (`ml_macro_indicators`, the cycle's macro block).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MacroIndicatorRow {
    /// `INFLASI`, `PERTANIAN`, `TENAGA_KERJA`, `NERACA_EKONOMI`, `KONSUMSI_PENDAPATAN`, `KEHUTANAN`, `PERIKANAN`.
    pub domain: String,
    /// Indicator name of `indikator_makro` (`nilai_tukar_petani`, `inflasi_year_on_year`, …).
    pub indikator: String,
    pub wilayah_kode: String,
    /// First day of the period.
    pub periode: NaiveDate,
    pub nilai: f64,
    pub satuan: String,
    /// Change against the previous period of the series: points for a percentage, percent otherwise.
    pub perubahan: Option<f64>,
    pub sumber: String,
    pub is_carried_forward: bool,
    /// Newest period of the series.
    pub last_available_date: Option<NaiveDate>,
}

/// Consolidated outputs from a single training/update cycle ready for atomic 3-step commit
/// (S3 Parquet archive -> PostgreSQL hot window tx -> Redis epoch/SSE).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CycleOutputs {
    pub summary: CycleSummary,
    pub forecasts: Vec<ForecastResult>,
    pub clusters: Vec<RegionCluster>,
    pub risk_predictions: Vec<RiskPrediction>,
    pub xai: Vec<XaiExplanation>,
    pub ews_signals: Vec<AlertSignal>,
    /// Official indicators the cycle read (absent in archives written before they were recorded).
    #[serde(default)]
    pub macro_indicators: Vec<MacroIndicatorRow>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn price_series_helpers_track_last_original_observation() {
        let d0 = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let d1 = NaiveDate::from_ymd_opt(2026, 6, 2).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 6, 3).unwrap();
        let s = PriceSeries {
            commodity_code: "CBM-KRT".into(),
            regency_code: "1171".into(),
            dates: vec![d0, d1, d2],
            log_prices: vec![(40_000.0_f64).ln(), (41_000.0_f64).ln(), (41_000.0_f64).ln()],
            is_original: vec![true, true, false],
            weights: vec![1.0, 1.0, 0.0],
            ages: vec![0.0, 0.0, 1.0],
            unit: "Rp/kg".into(),
            source_code: "PIHPS".into(),
        };
        assert_eq!(s.valid_point_count(), 2);
        assert_eq!(s.last_original_idx(), Some(1));
        assert_eq!(s.latest_age_days(), Some(1));
        assert_eq!(s.latest_date(), Some(d1));
        assert!((s.latest_price().unwrap() - 41_000.0).abs() < 1e-6);
    }

    #[test]
    fn quantile_point_enforces_monotonic_ordering() {
        let pt = QuantilePoint {
            horizon_days: 7,
            target_date: NaiveDate::from_ymd_opt(2026, 6, 10).unwrap(),
            p10: 45_000.0,
            p50: 40_000.0,
            p90: 42_000.0,
        }
        .sorted();
        assert_eq!((pt.p10, pt.p50, pt.p90), (40_000.0, 42_000.0, 45_000.0));
    }
}
