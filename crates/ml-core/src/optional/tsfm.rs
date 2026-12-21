//! Time-Series Foundation Model (TSFM) contract (`#[cfg(feature = "tsfm")]`).

pub const FEATURE_NAME: &str = "tsfm";

pub fn zero_shot_supported(series_len: usize) -> bool {
    series_len >= 16
}
