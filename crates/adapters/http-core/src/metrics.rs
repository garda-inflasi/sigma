//! Per-route Prometheus RED metrics (`Rate`, `Errors`, `Duration` histogram)
//! recorded inside L2 middleware with bounded route-template labels (no raw IDs).

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

pub const LATENCY_BUCKETS_SECS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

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

#[derive(Debug, Default)]
struct Inner {
    requests: BTreeMap<(String, String, u16), u64>,
    errors: BTreeMap<(String, String, u16), u64>,
    durations: BTreeMap<(String, String), RouteHist>,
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
}
