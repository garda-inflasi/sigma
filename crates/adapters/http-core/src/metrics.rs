//! Per-route Prometheus RED metrics (`Rate`, `Errors`, `Duration` histogram)
//! recorded inside L2 middleware with bounded route-template labels (no raw IDs).

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub const LATENCY_BUCKETS_SECS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

/// Time between recording a price and receiving it: from a minute to a week without signal.
const DELAY_BUCKETS_SECS: [f64; 7] = [60.0, 300.0, 3600.0, 21_600.0, 86_400.0, 259_200.0, 604_800.0];

/// Time between the phone coming online and the price being stored; the goal is 99% within 300 seconds.
const ONLINE_BUCKETS_SECS: [f64; 6] = [10.0, 30.0, 60.0, 300.0, 900.0, 3600.0];

const MAX_VERSIONS: usize = 50;

/// Outcome of one item of a synchronised queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HasilItem {
    Baru,
    Ulangan,
    Konflik,
    /// The item has to change before it can be stored.
    Ditolak,
    /// To be sent again as it is.
    Gagal,
}

impl HasilItem {
    fn nama(self) -> &'static str {
        match self {
            Self::Baru => "baru",
            Self::Ulangan => "ulangan",
            Self::Konflik => "konflik",
            Self::Ditolak => "ditolak",
            Self::Gagal => "gagal",
        }
    }
}

#[derive(Debug, Clone)]
struct RouteHist {
    counts: Vec<u64>, // len == LATENCY_BUCKETS_SECS.len() + 1 (+Inf)
    sum_secs: f64,
    total: u64,
}

impl Default for RouteHist {
    fn default() -> Self {
        Self {
            counts: vec![0; LATENCY_BUCKETS_SECS.len() + 1],
            sum_secs: 0.0,
            total: 0,
        }
    }
}

#[derive(Debug)]
struct Inner {
    requests: BTreeMap<(String, String, u16), u64>,
    errors: BTreeMap<(String, String, u16), u64>,
    durations: BTreeMap<(String, String), RouteHist>,
    items: BTreeMap<HasilItem, u64>,
    versions: BTreeMap<(&'static str, String), u64>,
    item_delays: Sebaran<{ DELAY_BUCKETS_SECS.len() }>,
    items_since_online: Sebaran<{ ONLINE_BUCKETS_SECS.len() }>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            requests: BTreeMap::new(),
            errors: BTreeMap::new(),
            durations: BTreeMap::new(),
            items: BTreeMap::new(),
            versions: BTreeMap::new(),
            item_delays: Sebaran::baru(DELAY_BUCKETS_SECS),
            items_since_online: Sebaran::baru(ONLINE_BUCKETS_SECS),
        }
    }
}

/// Cumulative histogram with fixed bounds.
#[derive(Debug)]
struct Sebaran<const N: usize> {
    batas: [f64; N],
    jumlah: [u64; N],
    sum: f64,
    total: u64,
}

impl<const N: usize> Sebaran<N> {
    fn baru(batas: [f64; N]) -> Self {
        Self { batas, jumlah: [0; N], sum: 0.0, total: 0 }
    }

    fn catat(&mut self, lama: Duration) {
        let secs = lama.as_secs_f64();
        self.total += 1;
        self.sum += secs;
        for (n, bound) in self.jumlah.iter_mut().zip(self.batas) {
            *n += u64::from(secs <= bound);
        }
    }

    fn tulis(&self, out: &mut String, nama: &str, arti: &str) {
        if self.total == 0 {
            return;
        }
        out.push_str(&format!("# HELP {nama} {arti}\n# TYPE {nama} histogram\n"));
        for (n, bound) in self.jumlah.iter().zip(self.batas) {
            out.push_str(&format!("{nama}_bucket{{le=\"{bound}\"}} {n}\n"));
        }
        let (total, sum) = (self.total, self.sum);
        out.push_str(&format!("{nama}_bucket{{le=\"+Inf\"}} {total}\n{nama}_sum {sum:.3}\n{nama}_count {total}\n"));
    }
}

/// Thread-safe Prometheus RED metrics registry shared between L2 middleware & `:9090/metrics`.
#[derive(Debug, Clone, Default)]
pub struct RedMetrics(Arc<RwLock<Inner>>);

impl RedMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one completed HTTP request with bounded route template label.
    pub fn record(&self, method: &str, route: &str, status: u16, elapsed: Duration) {
        let secs = elapsed.as_secs_f64();
        let Ok(mut inner) = self.0.write() else {
            return;
        };
        *inner
            .requests
            .entry((method.to_string(), route.to_string(), status))
            .or_insert(0) += 1;
        if status >= 400 {
            *inner
                .errors
                .entry((method.to_string(), route.to_string(), status))
                .or_insert(0) += 1;
        }
        let hist = inner
            .durations
            .entry((method.to_string(), route.to_string()))
            .or_default();
        hist.total += 1;
        hist.sum_secs += secs;
        for (idx, &bound) in LATENCY_BUCKETS_SECS.iter().enumerate() {
            if secs <= bound {
                hist.counts[idx] += 1;
            }
        }
        let last = hist.counts.len() - 1;
        hist.counts[last] += 1;
    }

    /// One request of a mobile application. The version is written by the client, so only so many are kept apart.
    pub fn record_version(&self, platform: &'static str, versi: String) {
        let Ok(mut inner) = self.0.write() else {
            return;
        };
        let mut kunci = (platform, versi);
        if inner.versions.len() >= MAX_VERSIONS && !inner.versions.contains_key(&kunci) {
            kunci.1 = "lain".into();
        }
        *inner.versions.entry(kunci).or_insert(0) += 1;
    }

    pub fn record_item(&self, hasil: HasilItem) {
        if let Ok(mut inner) = self.0.write() {
            *inner.items.entry(hasil).or_insert(0) += 1;
        }
    }

    /// How long a stored item waited on the phone.
    pub fn record_item_delay(&self, jeda: Duration) {
        if let Ok(mut inner) = self.0.write() {
            inner.item_delays.catat(jeda);
        }
    }

    /// How long the phone had been online when an item was stored.
    pub fn record_item_since_online(&self, lama: Duration) {
        if let Ok(mut inner) = self.0.write() {
            inner.items_since_online.catat(lama);
        }
    }

    /// Render Prometheus text exposition format (`0.0.4`).
    pub fn render_prometheus(&self) -> String {
        let mut out = String::from(
            "# HELP apiv2_up Process liveness gauge\n\
             # TYPE apiv2_up gauge\n\
             apiv2_up 1\n\
             # HELP http_requests_total Total HTTP requests by method, route template, and status\n\
             # TYPE http_requests_total counter\n",
        );
        let Ok(inner) = self.0.read() else {
            return out;
        };
        for ((m, r, s), c) in &inner.requests {
            out.push_str(&format!(
                "http_requests_total{{method=\"{m}\",route=\"{r}\",status=\"{s}\"}} {c}\n"
            ));
        }
        out.push_str(
            "# HELP http_request_errors_total Total HTTP 4xx/5xx responses by method, route template, and status\n\
             # TYPE http_request_errors_total counter\n",
        );
        for ((m, r, s), c) in &inner.errors {
            out.push_str(&format!(
                "http_request_errors_total{{method=\"{m}\",route=\"{r}\",status=\"{s}\"}} {c}\n"
            ));
        }
        out.push_str(
            "# HELP http_request_duration_seconds HTTP request latency histogram\n\
             # TYPE http_request_duration_seconds histogram\n",
        );
        for ((m, r), h) in &inner.durations {
            for (idx, &bound) in LATENCY_BUCKETS_SECS.iter().enumerate() {
                out.push_str(&format!(
                    "http_request_duration_seconds_bucket{{method=\"{m}\",route=\"{r}\",le=\"{bound}\"}} {}\n",
                    h.counts[idx]
                ));
            }
            let last = h.counts.len() - 1;
            out.push_str(&format!(
                "http_request_duration_seconds_bucket{{method=\"{m}\",route=\"{r}\",le=\"+Inf\"}} {}\n",
                h.counts[last]
            ));
            out.push_str(&format!(
                "http_request_duration_seconds_sum{{method=\"{m}\",route=\"{r}\"}} {:.6}\n",
                h.sum_secs
            ));
            out.push_str(&format!(
                "http_request_duration_seconds_count{{method=\"{m}\",route=\"{r}\"}} {}\n",
                h.total
            ));
        }
        if !inner.versions.is_empty() {
            out.push_str(
                "# HELP mobile_requests_by_version_total Requests by version of the application\n\
                 # TYPE mobile_requests_by_version_total counter\n",
            );
            for ((platform, versi), c) in &inner.versions {
                out.push_str(&format!(
                    "mobile_requests_by_version_total{{platform=\"{platform}\",versi=\"{versi}\"}} {c}\n"
                ));
            }
        }
        if !inner.items.is_empty() {
            out.push_str(
                "# HELP mobile_sync_items_total Items of synchronised queues by outcome\n\
                 # TYPE mobile_sync_items_total counter\n",
            );
            for (hasil, c) in &inner.items {
                out.push_str(&format!("mobile_sync_items_total{{hasil=\"{}\"}} {c}\n", hasil.nama()));
            }
        }
        let arti = "Time between recording a price and receiving it";
        inner.item_delays.tulis(&mut out, "mobile_sync_delay_seconds", arti);
        let arti = "Time between the phone coming online and the price being stored";
        inner.items_since_online.tulis(&mut out, "mobile_sync_online_seconds", arti);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn red_metrics_renders_rate_errors_and_histogram_buckets() {
        let m = RedMetrics::new();
        m.record("GET", "/v1/dashboard/eksekutif", 200, Duration::from_millis(4));
        m.record("GET", "/v1/dashboard/eksekutif", 500, Duration::from_millis(120));
        let txt = m.render_prometheus();
        assert!(txt.contains("http_requests_total{method=\"GET\",route=\"/v1/dashboard/eksekutif\",status=\"200\"} 1"));
        assert!(txt.contains("http_request_errors_total{method=\"GET\",route=\"/v1/dashboard/eksekutif\",status=\"500\"} 1"));
        assert!(txt.contains("http_request_duration_seconds_bucket{method=\"GET\",route=\"/v1/dashboard/eksekutif\",le=\"0.005\"} 1"));
        assert!(txt.contains("http_request_duration_seconds_count{method=\"GET\",route=\"/v1/dashboard/eksekutif\"} 2"));
    }

    #[test]
    fn items_of_a_queue_are_counted_by_outcome_and_delay() {
        let m = RedMetrics::new();
        assert!(!m.render_prometheus().contains("mobile_sync"));
        m.record_item(HasilItem::Baru);
        m.record_item(HasilItem::Baru);
        m.record_item(HasilItem::Gagal);
        m.record_item_delay(Duration::from_secs(120));
        assert!(!m.render_prometheus().contains("mobile_sync_online"));
        m.record_item_since_online(Duration::from_secs(299));
        m.record_item_since_online(Duration::from_secs(301));
        let txt = m.render_prometheus();
        for baris in [
            "mobile_sync_online_seconds_bucket{le=\"300\"} 1",
            "mobile_sync_online_seconds_count 2",
            "mobile_sync_items_total{hasil=\"baru\"} 2",
            "mobile_sync_items_total{hasil=\"gagal\"} 1",
            "mobile_sync_delay_seconds_bucket{le=\"60\"} 0",
            "mobile_sync_delay_seconds_bucket{le=\"300\"} 1",
            "mobile_sync_delay_seconds_bucket{le=\"+Inf\"} 1",
            "mobile_sync_delay_seconds_sum 120.000",
        ] {
            assert!(txt.lines().any(|l| l == baris), "{baris}\n{txt}");
        }
    }

    #[test]
    fn versions_a_client_makes_up_do_not_grow_the_metrics() {
        let m = RedMetrics::new();
        for n in 0..200 {
            m.record_version("android", format!("1.0.{n}"));
        }
        m.record_version("android", "1.0.0".into());
        let teks = m.render_prometheus();
        assert!(teks.contains("mobile_requests_by_version_total{platform=\"android\",versi=\"1.0.0\"} 2\n"));
        assert!(teks.contains("versi=\"lain\"} 150\n"));
    }
}
