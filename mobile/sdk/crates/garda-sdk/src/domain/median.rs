use crate::domain::price::PriceType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MedianScope {
    Market,
    /// Too few prices in the market itself, so the median is of its regency.
    Regency,
}

/// Median of the validated prices of the last 7 days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MedianReference {
    pub market_id: String,
    pub commodity_id: String,
    pub price_type: PriceType,
    pub scope: MedianScope,
    pub median: i64,
    pub sample_count: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviationLevel {
    SharpDrop,
    Drop,
    Stable,
    Rise,
    SharpRise,
    ExtremeRise,
}

/// How far a price is from its median. Without a median there is none, instead of 0%.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PriceDeviation {
    pub percent: f64,
    pub level: DeviationLevel,
}

/// From this distance the officer is asked to look again.
const FAR_PERCENT: i128 = 7;

impl PriceDeviation {
    pub fn between(price: i64, median: i64) -> Option<Self> {
        if median <= 0 {
            return None;
        }
        let (price, median) = (i128::from(price), i128::from(median));
        let difference = (price - median) * 100;
        // Whole numbers, so a price exactly on a bound never falls beside it. The upper bound belongs to its range.
        let is_at_most = |percent: i128| difference <= percent * median;
        let level = if is_at_most(-8) {
            DeviationLevel::SharpDrop
        } else if is_at_most(-3) {
            DeviationLevel::Drop
        } else if is_at_most(3) {
            DeviationLevel::Stable
        } else if is_at_most(7) {
            DeviationLevel::Rise
        } else if is_at_most(12) {
            DeviationLevel::SharpRise
        } else {
            DeviationLevel::ExtremeRise
        };
        Some(Self {
            percent: difference as f64 / median as f64,
            level,
        })
    }

    /// Whether `price` deserves a second look before it is sent.
    pub fn is_far(price: i64, median: i64) -> bool {
        let difference = (i128::from(price) - i128::from(median)).abs() * 100;
        median > 0 && difference >= FAR_PERCENT * i128::from(median)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upper_bound_belongs_to_its_range() {
        use DeviationLevel::*;
        for (price, level) in [
            (50_000, SharpDrop),
            (92_000, SharpDrop),
            (92_001, Drop),
            (97_000, Drop),
            (97_001, Stable),
            (100_000, Stable),
            (103_000, Stable),
            (103_001, Rise),
            (107_000, Rise),
            (107_001, SharpRise),
            (112_000, SharpRise),
            (112_001, ExtremeRise),
        ] {
            assert_eq!(
                PriceDeviation::between(price, 100_000).unwrap().level,
                level,
                "{price}"
            );
        }
        // 3% of 39,500 in floating point is not exactly 1,185.
        assert_eq!(PriceDeviation::between(40_685, 39_500).unwrap().level, Stable);
    }

    #[test]
    fn without_a_median_there_is_no_comparison() {
        assert_eq!(PriceDeviation::between(1_000, 0), None);
        assert!(!PriceDeviation::is_far(1_000, 0));
    }

    #[test]
    fn seven_percent_either_way_is_far() {
        for (price, is_far) in [(93_000, true), (93_001, false), (106_999, false), (107_000, true)] {
            assert_eq!(PriceDeviation::is_far(price, 100_000), is_far, "{price}");
        }
    }
}
