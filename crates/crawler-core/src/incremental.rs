//! Incremental synchronisation rules shared by every source: the rolling window of a daily run, the pieces of a
//! full backfill, the 08:00 WIB slot of the official sources and row-level deduplication.
//!
//! Pure: the caller supplies today's date and the keys that are already stored.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Days, FixedOffset, NaiveDate, Timelike, Utc, Weekday};
use serde::Serialize;

use crate::domain::entities::DataPoint;
use crate::schema::sha256_hex;

/// Days before and after today a daily run may read.
pub const ROLLING_WINDOW_DAYS: u64 = 7;
/// Hour (WIB) of the slot of [`OFFICIAL_SLOT_SOURCES`], Monday to Saturday.
pub const OFFICIAL_SLOT_HOUR_WIB: u32 = 8;
/// Sources of the 08:00 WIB slot; they are left out of the 06:00 slot of the other sources. SP2KP is not one of them:
/// it publishes a day in the afternoon of that day, and most price series wait for it.
pub const OFFICIAL_SLOT_SOURCES: &[&str] = &["DJPK"];

/// Current time in Western Indonesia (UTC+7, no daylight saving).
pub fn to_wib(now: DateTime<Utc>) -> DateTime<FixedOffset> {
    match FixedOffset::east_opt(7 * 3600) {
        Some(tz) => now.with_timezone(&tz),
        None => now.fixed_offset(),
    }
}

/// `[today - 7 days, today + 7 days]`, both inclusive.
pub fn rolling_window(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let days = Days::new(ROLLING_WINDOW_DAYS);
    (
        today.checked_sub_days(days).unwrap_or(today),
        today.checked_add_days(days).unwrap_or(today),
    )
}

/// Day of the 08:00 WIB slot that is due at `now`: Monday to Saturday from 08:00, never on Sunday.
///
/// A service that starts later on such a day still runs that day's slot; the caller remembers finished days.
pub fn official_slot_due(now: DateTime<Utc>) -> Option<NaiveDate> {
    let local = to_wib(now);
    (local.weekday() != Weekday::Sun && local.hour() >= OFFICIAL_SLOT_HOUR_WIB).then(|| local.date_naive())
}

/// Days of a month on which the inflation release of the month before is looked for.
pub const RELEASE_WATCH_DAYS: u32 = 5;
/// Hours (WIB) of the checks on those days, next to the daily 06:00 run. BPS holds its press conference around 11:00.
pub const RELEASE_WATCH_HOURS_WIB: [u32; 3] = [12, 15, 18];

/// First day of the month before the one of `day`: the newest month whose inflation can be published.
pub fn previous_month(day: NaiveDate) -> NaiveDate {
    day.with_day(1).and_then(|d| d.pred_opt()).and_then(|d| d.with_day(1)).unwrap_or(day)
}

/// Hours (WIB) at which the daily prices and the weather are asked for again after the 06:00 run: a source may publish
/// today's figures at any time of the morning.
pub const DAILY_RECHECK_HOURS_WIB: [u32; 4] = [7, 8, 9, 10];
/// Hours (WIB) at which SP2KP is asked again: it publishes the prices of a day in the afternoon of that same day.
pub const AFTERNOON_RECHECK_HOURS_WIB: [u32; 2] = [16, 18];
/// Hour (WIB) of the second look of the day for annual tables; the 06:00 run is the first.
pub const ANNUAL_RECHECK_HOURS_WIB: [u32; 1] = [14];

/// `(day, hour)` of the newest of `hours` that has struck at `now`, or `None` before the first one of the day. A service
/// that starts late runs only the newest check, not every missed one.
pub fn check_due(now: DateTime<Utc>, hours: &[u32]) -> Option<(NaiveDate, u32)> {
    let local = to_wib(now);
    let hour = hours.iter().copied().filter(|h| *h <= local.hour()).max()?;
    Some((local.date_naive(), hour))
}

/// [`check_due`] of the monthly releases, on the first [`RELEASE_WATCH_DAYS`] days of a month.
pub fn release_check_due(now: DateTime<Utc>) -> Option<(NaiveDate, u32)> {
    check_due(now, &RELEASE_WATCH_HOURS_WIB).filter(|(day, _)| day.day() <= RELEASE_WATCH_DAYS)
}

/// One resumable piece of a backfill (or of a large daily run).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrawlChunk {
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Part of the regions, for a source too large to hold in memory at once; empty = all of them.
    pub part: String,
}

impl CrawlChunk {
    pub fn new(start: NaiveDate, end: NaiveDate) -> Self {
        Self { start, end, part: String::new() }
    }

    /// Suffix that keeps the run ids of the pieces of one backfill apart.
    pub fn id_suffix(&self) -> String {
        let range = format!("{}-{}", self.start.format("%Y%m%d"), self.end.format("%Y%m%d"));
        if self.part.is_empty() { range } else { format!("{range}-{}", self.part) }
    }
}

fn next_month(d: NaiveDate) -> Option<NaiveDate> {
    let (y, m) = if d.month() == 12 { (d.year() + 1, 1) } else { (d.year(), d.month() + 1) };
    NaiveDate::from_ymd_opt(y, m, 1)
}

/// Last day of the month of `d`.
pub fn month_end(d: NaiveDate) -> NaiveDate {
    next_month(d).and_then(|n| n.pred_opt()).unwrap_or(d)
}

/// `[start, end]` cut at month boundaries, newest month first: a stopped backfill has the useful years already.
pub fn month_chunks(start: NaiveDate, end: NaiveDate) -> Vec<CrawlChunk> {
    let mut out = Vec::new();
    let mut from = start;
    while from <= end {
        out.push(CrawlChunk::new(from, month_end(from).min(end)));
        let Some(next) = next_month(from) else { break };
        from = next;
    }
    out.reverse();
    out
}

/// `[start, end]` cut at year boundaries, newest year first.
pub fn year_chunks(start: NaiveDate, end: NaiveDate) -> Vec<CrawlChunk> {
    let mut out: Vec<CrawlChunk> = (start.year()..=end.year())
        .filter_map(|y| {
            let from = NaiveDate::from_ymd_opt(y, 1, 1)?.max(start);
            let to = NaiveDate::from_ymd_opt(y, 12, 31)?.min(end);
            (from <= to).then(|| CrawlChunk::new(from, to))
        })
        .collect();
    out.reverse();
    out
}

/// Fingerprint of what the source said: value, unit, indicator, commodity and region.
///
/// URLs and attributes are left out on purpose. They carry the requested window or derived figures, and would
/// make an unchanged value look revised on every run.
pub fn record_hash(p: &DataPoint) -> String {
    hash_with_value(p, p.value.map(|v| if in_rupiah(p) { v.round() } else { v }))
}

/// Sums in rupiah: the DJPK portal adds fractions in floating point, so the same figure comes back as `…289.2` now
/// and `…289.3` a minute later. A change of less than one rupiah is no revision; one of two or more always is.
fn in_rupiah(p: &DataPoint) -> bool {
    p.series.unit == "Rp"
}

/// Fingerprints a stored row may have and still be the same figure: the whole rupiahs around the value (it may have
/// been rounded to either side), and the value as sent, which is how rows were stored before sums were rounded.
fn equivalent_hashes(p: &DataPoint) -> Vec<String> {
    match p.value {
        Some(v) if in_rupiah(p) => [v.floor(), v.ceil(), v].map(|x| hash_with_value(p, Some(x))).to_vec(),
        _ => Vec::new(),
    }
}

fn hash_with_value(p: &DataPoint, value: Option<f64>) -> String {
    let value = value.map_or_else(|| "null".to_string(), |v| format!("{v:?}"));
    let text = [
        value.as_str(),
        &p.series.unit,
        &p.series.indicator,
        p.series.commodity_code.as_deref().unwrap_or(""),
        p.series.regency_code.as_deref().unwrap_or(""),
        if p.is_carried_forward { "cf" } else { "" },
    ]
    .join("\u{1f}");
    // 128 bits are plenty to compare two versions of one key, and the table holds millions of them.
    sha256_hex(text.as_bytes()).chars().take(32).collect()
}

/// `(series key, period)`: identity of a row within one dataset.
pub type RowKey = (String, NaiveDate);

/// Key of one stored row with the fingerprint it was stored with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataKey {
    pub series_key: String,
    pub period: NaiveDate,
    pub hash: String,
}

/// Rows to write, and what was left out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DedupOutcome {
    /// New rows and revisions, in the order the source sent them.
    pub fresh: Vec<DataPoint>,
    /// Key and fingerprint of every row in `fresh`.
    pub fresh_keys: Vec<DataKey>,
    /// Keys that were already stored unchanged.
    pub seen_keys: Vec<RowKey>,
    pub summary: DedupSummary,
}

/// Row counts of one deduplicated run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct DedupSummary {
    /// Rows whose key was not stored yet.
    pub baru: usize,
    /// Rows whose stored value the source has changed.
    pub revisi: usize,
    /// Rows left out because they are already stored.
    pub duplikat: usize,
    /// Changed rows left out because revisions are not accepted.
    pub revisi_ditolak: usize,
}

/// Keep only rows that are not stored yet, or whose value changed when `allow_revision`.
///
/// Rows of one crawl with the same key and the same content are written once. When a source sends several
/// *different* rows under one key (some web tables do), they are judged together, so none is lost.
pub fn dedup_points(
    points: Vec<DataPoint>,
    stored: &HashMap<RowKey, String>,
    allow_revision: bool,
) -> DedupOutcome {
    let mut out = DedupOutcome::default();
    let mut groups: BTreeMap<RowKey, Vec<String>> = BTreeMap::new();
    let mut equivalent: HashMap<RowKey, Vec<String>> = HashMap::new();
    let mut unique = Vec::with_capacity(points.len());
    for p in points {
        let key = (p.series.series_key.clone(), p.period);
        let hash = record_hash(&p);
        let hashes = groups.entry(key.clone()).or_default();
        if hashes.contains(&hash) {
            out.summary.duplikat += 1;
            continue;
        }
        hashes.push(hash);
        equivalent.entry(key.clone()).or_insert_with(|| equivalent_hashes(&p));
        unique.push((key, p));
    }

    let mut write: HashMap<&RowKey, bool> = HashMap::with_capacity(groups.len());
    for (key, hashes) in &mut groups {
        hashes.sort();
        let hash = match hashes.as_slice() {
            [one] => one.clone(),
            many => sha256_hex(many.join(",").as_bytes()).chars().take(32).collect(),
        };
        let rows = hashes.len();
        let fresh = match stored.get(key) {
            Some(known)
                if *known == hash
                    || (rows == 1 && equivalent.get(key).is_some_and(|same| same.contains(known))) =>
            {
                out.summary.duplikat += rows;
                out.seen_keys.push(key.clone());
                false
            }
            Some(_) if !allow_revision => {
                out.summary.revisi_ditolak += rows;
                false
            }
            Some(_) => {
                out.summary.revisi += rows;
                true
            }
            None => {
                out.summary.baru += rows;
                true
            }
        };
        if fresh {
            out.fresh_keys.push(DataKey { series_key: key.0.clone(), period: key.1, hash });
        }
        write.insert(key, fresh);
    }
    out.fresh = unique
        .into_iter()
        .filter(|(key, _)| write.get(key).copied().unwrap_or(true))
        .map(|(_, p)| p)
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entities::TimeSeriesSpec;
    use crate::domain::enums::Frequency;
    use chrono::TimeZone;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default()
    }

    fn point(series: &str, period: NaiveDate, value: f64, url: &str) -> DataPoint {
        let spec = TimeSeriesSpec {
            source_code: "SP2KP".into(),
            dataset_name: "ds".into(),
            collection: "c".into(),
            series_key: series.into(),
            indicator: "harga".into(),
            unit: "Rp/kg".into(),
            frequency: Frequency::Daily,
            commodity_code: Some("BWM".into()),
            regency_code: Some("1171".into()),
            source_url: String::new(),
            validation_status: String::new(),
        };
        DataPoint::fresh(spec, period, value, url, BTreeMap::new())
    }

    fn store(known: &mut HashMap<RowKey, String>, out: &DedupOutcome) {
        known.extend(out.fresh_keys.iter().map(|k| ((k.series_key.clone(), k.period), k.hash.clone())));
    }

    /// Two daily runs, one week apart in their windows by a single day: only the new day is written.
    #[test]
    fn an_overlapping_second_run_writes_only_rows_that_are_missing() {
        let crawl = |today: NaiveDate, url: &str| -> Vec<DataPoint> {
            let (from, to) = rolling_window(today);
            from.iter_days()
                .take_while(|day| *day <= to.min(today))
                .flat_map(|day| [point("BWM:1171", day, 30_000.0, url), point("BWP:1171", day, 31_000.0, url)])
                .collect()
        };
        let mut known = HashMap::new();
        let first = dedup_points(crawl(d(2026, 12, 21), "u1"), &known, true);
        assert_eq!((first.fresh.len(), first.summary.duplikat), (16, 0));
        store(&mut known, &first);

        // The URL holds the window, so it differs; the values do not.
        let second = dedup_points(crawl(d(2026, 12, 22), "u2"), &known, true);
        assert_eq!((second.fresh.len(), second.summary.baru, second.summary.duplikat), (2, 2, 14));
        assert!(second.fresh.iter().all(|p| p.period == d(2026, 12, 22)));
        store(&mut known, &second);

        let third = dedup_points(crawl(d(2026, 12, 22), "u3"), &known, true);
        assert!(third.fresh.is_empty() && third.fresh_keys.is_empty());
        assert_eq!(third.summary.duplikat, 16);
        assert_eq!(known.len(), 18, "tidak ada kunci ganda");
    }

    #[test]
    fn a_revision_is_written_only_when_allowed() {
        let day = d(2026, 12, 21);
        let mut known = HashMap::new();
        let first = dedup_points(vec![point("a", day, 1.0, "")], &known, true);
        store(&mut known, &first);
        let revised = || vec![point("a", day, 2.0, "")];
        let refused = dedup_points(revised(), &known, false);
        assert!(refused.fresh.is_empty());
        assert_eq!(refused.summary.revisi_ditolak, 1);
        let accepted = dedup_points(revised(), &known, true);
        assert_eq!((accepted.fresh.len(), accepted.summary.revisi, accepted.summary.baru), (1, 1, 0));
    }

    #[test]
    fn a_fraction_of_a_rupiah_is_no_revision_of_a_sum() {
        let day = d(2026, 10, 1);
        let sum = |value: f64| {
            let mut p = point("apbd", day, value, "");
            p.series.unit = "Rp".into();
            p
        };
        // Pairs the portal really sent 25 minutes apart, also across a half and across a whole rupiah.
        for (before, after) in [
            (1_457_089_715_289.2, 1_457_089_715_289.3),
            (1_940_878_557_017.5, 1_940_878_557_017.4),
            (1_855_084_247_993.9, 1_855_084_247_994.1),
            (1_269_189_006_116.1, 1_269_189_006_116.0),
        ] {
            let mut known = HashMap::new();
            let first = dedup_points(vec![sum(before)], &known, true);
            assert_eq!(first.fresh[0].value, Some(before), "the row keeps the figure as sent");
            store(&mut known, &first);
            let again = dedup_points(vec![sum(after)], &known, true).summary;
            assert_eq!((again.duplikat, again.revisi), (1, 0), "{before} {after}");
            // The stored figure is known to the whole rupiah only, so a change is certain to be seen from two rupiah on.
            for change in [-2.0, 2.0] {
                let revised = dedup_points(vec![sum(before + change)], &known, true).summary;
                assert_eq!((revised.duplikat, revised.revisi), (0, 1), "{before} {change}");
            }
            // Rows stored before sums were rounded are recognised too.
            known.insert(("apbd".into(), day), hash_with_value(&sum(before), Some(before)));
            assert_eq!(dedup_points(vec![sum(before)], &known, true).summary.duplikat, 1);
        }
        // Prices are compared exactly.
        let mut known = HashMap::new();
        store(&mut known, &dedup_points(vec![point("a", day, 100.0, "")], &HashMap::new(), true));
        assert_eq!(dedup_points(vec![point("a", day, 100.4, "")], &known, true).summary.revisi, 1);
    }

    #[test]
    fn rows_sharing_a_key_are_kept_together_and_exact_copies_once() {
        let day = d(2026, 1, 1);
        let rows = || vec![point("k", day, 1.0, ""), point("k", day, 2.0, ""), point("k", day, 1.0, "")];
        let mut known = HashMap::new();
        let first = dedup_points(rows(), &known, true);
        assert_eq!((first.fresh.len(), first.fresh_keys.len(), first.summary.duplikat), (2, 1, 1));
        store(&mut known, &first);
        // Same rows in another order are still the same data.
        let mut again = rows();
        again.reverse();
        assert!(dedup_points(again, &known, true).fresh.is_empty());
    }

    #[test]
    fn window_is_one_week_either_way_across_a_year_end() {
        assert_eq!(rolling_window(d(2026, 12, 28)), (d(2026, 12, 21), d(2027, 1, 4)));
    }

    #[test]
    fn official_slot_runs_from_eight_wib_monday_to_saturday_only() {
        let at = |day: u32, h: u32, m: u32| Utc.with_ymd_and_hms(2026, 12, day, h, m, 0).single().unwrap_or_default();
        // 2026-12-21 is a Monday; 08:00 WIB is 01:00 UTC.
        for day in 21..=26 {
            assert_eq!(official_slot_due(at(day, 0, 59)), None, "{day} 07:59 WIB");
            assert_eq!(official_slot_due(at(day, 1, 0)), Some(d(2026, 12, day)), "{day} 08:00 WIB");
        }
        for (h, m) in [(0, 59), (1, 0), (12, 0), (16, 59)] {
            assert_eq!(official_slot_due(at(27, h, m)), None, "Minggu {h}:{m} UTC");
        }
        // Saturday 17:00 UTC is already Sunday in WIB; Sunday 17:00 UTC is Monday 00:00 WIB.
        assert_eq!(official_slot_due(at(26, 17, 0)), None);
        assert_eq!(official_slot_due(at(27, 17, 0)), None);
        assert_eq!(official_slot_due(at(28, 1, 0)), Some(d(2026, 12, 28)));
    }

    #[test]
    fn chunks_cover_the_range_once_newest_first() {
        let months = month_chunks(d(2024, 1, 15), d(2024, 3, 10));
        assert_eq!(
            months.iter().map(|c| (c.start, c.end)).collect::<Vec<_>>(),
            [(d(2024, 3, 1), d(2024, 3, 10)), (d(2024, 2, 1), d(2024, 2, 29)), (d(2024, 1, 15), d(2024, 1, 31))]
        );
        assert_eq!(months[0].id_suffix(), "20240301-20240310");
        let years = year_chunks(d(2024, 5, 1), d(2026, 2, 1));
        assert_eq!(years.len(), 3);
        assert_eq!((years[0].start, years[2].end), (d(2026, 1, 1), d(2024, 12, 31)));
        assert!(month_chunks(d(2025, 1, 2), d(2025, 1, 1)).is_empty());
    }
}
