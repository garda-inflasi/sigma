//! Domain constants, model history thresholds, and leakage guard parameters.
//!
//! Mirrors `apps/ml/src/garda_ml/config/constants.py` verbatim.

pub const DEFAULT_HORIZONS: [u32; 3] = [7, 14, 30];
/// Days of observed prices published next to each forecast.
pub const FORECAST_HISTORY_DAYS: usize = 30;
pub const DEFAULT_QUANTILES: [f64; 3] = [0.1, 0.5, 0.9];
pub const DEFAULT_LAGS: [u32; 5] = [1, 3, 7, 14, 30];

/// Weighted reliability hierarchy for internal field entries (rejected entries excluded).
pub const FIELD_WEIGHT_PUBLISHED: f64 = 1.0;
pub const FIELD_WEIGHT_VALIDATED: f64 = 0.8;
pub const FIELD_WEIGHT_SUBMITTED: f64 = 0.3;

/// Returns the reliability weight for a field validation status, or `None` if excluded.
pub fn field_status_weight(status: &str) -> Option<f64> {
    match status {
        "DIPUBLIKASI" => Some(FIELD_WEIGHT_PUBLISHED),
        "DIVALIDASI" => Some(FIELD_WEIGHT_VALIDATED),
        "DIAJUKAN" => Some(FIELD_WEIGHT_SUBMITTED),
        _ => None,
    }
}

/// Official price source preference order per commodity x regency series.
pub const OFFICIAL_PRICE_SOURCES: [&str; 3] = ["PIHPS", "SP2KP", "BAPANAS"];
pub const FIELD_CONSUMER_TYPE: &str = "KONSUMEN";

/// Climate reanalysis lags real time; enforce t - 2 availability cutoff for train/inference parity.
pub const WEATHER_AVAILABILITY_LAG_DAYS: u32 = 2;

/// Conservative release-date lag (calendar days after period end) when explicit release_date is absent.
pub const RELEASE_LAG_DAILY_DAYS: u32 = 1;
pub const RELEASE_LAG_MONTHLY_DAYS: u32 = 35;
pub const RELEASE_LAG_QUARTERLY_DAYS: u32 = 60;
pub const RELEASE_LAG_ANNUAL_DAYS: u32 = 120;

/// Returns the conservative release lag in calendar days for a data frequency key.
pub fn release_lag_days(frequency: &str) -> Option<u32> {
    match frequency {
        "HARIAN" => Some(RELEASE_LAG_DAILY_DAYS),
        "BULANAN" => Some(RELEASE_LAG_MONTHLY_DAYS),
        "TRIWULANAN" => Some(RELEASE_LAG_QUARTERLY_DAYS),
        "TAHUNAN" => Some(RELEASE_LAG_ANNUAL_DAYS),
        _ => None,
    }
}

/// Minimum valid observation counts unlocking each estimator tier.
pub const FORECAST_MIN_POINTS: usize = 8;
pub const HOLT_WINTERS_MIN_POINTS: usize = 30;
pub const SARIMAX_MIN_POINTS: usize = 90;
pub const GLOBAL_MIN_POINTS: usize = 90;
pub const GNN_MIN_POINTS: usize = 180;

/// Maximum staleness tolerances in calendar days.
pub const MAX_TRAIN_ROW_STALE_DAYS: u32 = 7;
pub const MAX_LABEL_STALE_DAYS: u32 = 3;
pub const MAX_INFERENCE_STALE_DAYS: u32 = 14;
pub const MAX_FORECAST_STALE_DAYS: u32 = 45;

/// Champion selection & walk-forward backtest parameters.
pub const MIN_BASELINE_MARGIN: f64 = 0.05;
pub const N_SELECTION_FOLDS: usize = 4;
pub const N_HOLDOUT_FOLDS: usize = 1;
pub const MIN_SELECTION_FOLDS: usize = 2;
pub const SELECTION_STEP_DAYS: u32 = 30;
pub const N_ORIGINS_PER_FOLD: usize = 4;
pub const ORIGIN_STEP_DAYS: u32 = 7;

/// Risk classification thresholds & embargo parameters.
pub const CLASSIFICATION_MIN_OFFICIAL_MONTHS: usize = 24;
pub const CLASSIFICATION_MIN_AUX_ROWS: usize = 30;
pub const CLASSIFICATION_INDEX_HORIZON_DAYS: u32 = 30;
pub const CLASSIFICATION_OFFICIAL_EMBARGO_DAYS: u32 = 31;
pub const MIN_ROC_AUC_ELIGIBLE: f64 = 0.60;
pub const PRESSURE_THRESHOLD: f64 = 60.0;
pub const SURPLUS_THRESHOLD: f64 = 40.0;

/// Default serving hot-window retention in PostgreSQL (days); cold archive lives in S3 Parquet.
pub const HOT_WINDOW_DAYS: u32 = 90;

/// Stateless inference API validation limits (mirrors `entrypoints/inference_api.py`).
pub const INFERENCE_MAX_SERIES: usize = 100;
pub const INFERENCE_MAX_POINTS: usize = 2_000;
pub const INFERENCE_MAX_HORIZON: u32 = 90;
pub const INFERENCE_MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
pub const INFERENCE_Z_80: f64 = 1.2816;
pub const INFERENCE_SEASON_PERIOD: usize = 7;
pub const INFERENCE_MIN_TRAIN_DAYS: usize = 28;
pub const INFERENCE_ORIGIN_STEP: usize = 7;
pub const INFERENCE_MIN_FOLDS: usize = 2;
pub const INFERENCE_MIN_COVERAGE: f64 = 0.7;

/// Anomaly detection constants (mirrors `postprocessing/anomaly_detector.py`).
pub const ANOMALY_MAX_AGE_DAYS: u32 = 3;
pub const ANOMALY_MIN_WEIGHT: f64 = 0.8;
pub const ANOMALY_ROBUST_WINDOW_DAYS: usize = 180;
pub const ANOMALY_MIN_POINTS: usize = 45;
pub const ANOMALY_IF_N_ESTIMATORS: usize = 100;
pub const ANOMALY_IF_CONTAMINATION: f64 = 0.01;
pub const ANOMALY_IF_MAX_ROWS: usize = 50_000;

/// S3 object key prefixes so a single bucket (e.g. Cloudflare R2) cleanly isolates all 4 data zones.
pub const S3_PREFIX_RAW: &str = "raw";
pub const S3_PREFIX_SILVER: &str = "silver";
pub const S3_PREFIX_GOLD_DELTA: &str = "gold/delta";
pub const S3_PREFIX_GOLD_SNAPSHOTS: &str = "gold/snapshots";
pub const S3_PREFIX_GOLD_SERVING: &str = "gold/serving";
pub const S3_PREFIX_MODELS: &str = "models";
pub const S3_PREFIX_MEMORY: &str = "memory";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_weights_exclude_rejected_entries() {
        assert_eq!(field_status_weight("DIPUBLIKASI"), Some(1.0));
        assert_eq!(field_status_weight("DIVALIDASI"), Some(0.8));
        assert_eq!(field_status_weight("DIAJUKAN"), Some(0.3));
        assert_eq!(field_status_weight("DITOLAK"), None);
        assert_eq!(field_status_weight("UNKNOWN"), None);
    }

    #[test]
    fn release_lags_match_contract() {
        assert_eq!(release_lag_days("HARIAN"), Some(1));
        assert_eq!(release_lag_days("BULANAN"), Some(35));
        assert_eq!(release_lag_days("TRIWULANAN"), Some(60));
        assert_eq!(release_lag_days("TAHUNAN"), Some(120));
        assert_eq!(release_lag_days("MINGGUAN"), None);
    }
}
