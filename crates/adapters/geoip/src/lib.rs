//! MaxMind `.mmdb` GeoIP adapter (graceful `None` fallback when absent) + User-Agent parser.

use std::net::IpAddr;
use std::sync::Arc;

use maxminddb::geoip2;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeoLocation {
    pub country: Option<String>,
    pub city: Option<String>,
}

#[derive(Clone)]
pub struct GeoIpAdapter {
    reader: Option<Arc<maxminddb::Reader<Vec<u8>>>>,
}

impl std::fmt::Debug for GeoIpAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeoIpAdapter")
            .field("loaded", &self.reader.is_some())
            .finish()
    }
}

impl GeoIpAdapter {
    pub fn from_env() -> Self {
        let path = std::env::var("GEOIP_DB_PATH")
            .ok()
            .filter(|s| !s.is_empty());
        Self::open_optional(path.as_deref())
    }

    pub fn open_optional(path: Option<&str>) -> Self {
        let Some(p) = path else {
            return Self { reader: None };
        };
        match maxminddb::Reader::open_readfile(p) {
            Ok(r) => {
                tracing::info!(path = p, "loaded GeoIP MMDB database");
                Self { reader: Some(Arc::new(r)) }
            }
            Err(e) => {
                tracing::warn!(path = p, error = %e, "GeoIP MMDB unavailable; degrading gracefully");
                Self { reader: None }
            }
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.reader.is_some()
    }

    pub fn lookup_str(&self, ip_str: &str) -> Option<GeoLocation> {
        let ip: IpAddr = ip_str.trim().parse().ok()?;
        self.lookup(ip)
    }

    pub fn lookup(&self, ip: IpAddr) -> Option<GeoLocation> {
        if ip.is_loopback() {
            return Some(GeoLocation {
                country: Some("LOCAL".into()),
                city: Some("Localhost".into()),
            });
        }
        let reader = self.reader.as_ref()?;
        let city: geoip2::City<'_> = reader.lookup(ip).ok()?.decode().ok()??;
        let country = city.country.iso_code.map(ToOwned::to_owned);
        let city_name = city.city.names.english.map(ToOwned::to_owned);
        Some(GeoLocation {
            country,
            city: city_name,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParsedUserAgent {
    pub browser: String,
    pub os: String,
    pub device: String,
}

/// Lightweight deterministic User-Agent parser matching session display metadata in Go `pkg/useragent`.
pub fn parse_user_agent(ua: &str) -> ParsedUserAgent {
    let l = ua.to_ascii_lowercase();
    let browser = if l.contains("edg/") {
        "Edge"
    } else if l.contains("opr/") || l.contains("opera") {
        "Opera"
    } else if l.contains("firefox/") {
        "Firefox"
    } else if l.contains("chrome/") || l.contains("crios/") {
        "Chrome"
    } else if l.contains("safari/") {
        "Safari"
    } else if l.contains("curl/") {
        "curl"
    } else {
        "Unknown"
    };
    let os = if l.contains("android") {
        "Android"
    } else if l.contains("iphone") || l.contains("ipad") || l.contains("ios") {
        "iOS"
    } else if l.contains("windows") {
        "Windows"
    } else if l.contains("mac os x") || l.contains("macintosh") {
        "macOS"
    } else if l.contains("linux") {
        "Linux"
    } else {
        "Unknown"
    };
    let device = if l.contains("ipad") || l.contains("tablet") {
        "Tablet"
    } else if l.contains("mobile") || l.contains("iphone") || l.contains("android") {
        "Mobile"
    } else {
        "Desktop"
    };
    ParsedUserAgent {
        browser: browser.into(),
        os: os.into(),
        device: device.into(),
    }
}

/// Browser and operating system named by a user agent. Order matters: most user agents name several browsers at once.
pub fn device_parts(ua: &str) -> (Option<&'static str>, Option<&'static str>) {
    const BROWSERS: &[(&str, &str)] = &[
        ("Edg/", "Edge"), ("EdgA/", "Edge"), ("EdgiOS/", "Edge"), ("OPR/", "Opera"), ("Opera", "Opera"),
        ("SamsungBrowser/", "Samsung Internet"), ("Firefox/", "Firefox"), ("FxiOS/", "Firefox"),
        ("CriOS/", "Chrome"), ("Chromium/", "Chromium"), ("Chrome/", "Chrome"), ("Safari/", "Safari"),
        ("curl/", "curl"), ("undici", "Node.js"), ("node", "Node.js"),
    ];
    const SYSTEMS: &[(&str, &str)] = &[
        ("Windows", "Windows"), ("Android", "Android"), ("iPhone", "iOS"), ("iPad", "iPadOS"), ("iPod", "iOS"),
        ("Mac OS X", "macOS"), ("Macintosh", "macOS"), ("CrOS", "ChromeOS"), ("Linux", "Linux"), ("X11", "Linux"),
    ];
    let find = |table: &[(&str, &'static str)]| table.iter().find(|(t, _)| ua.contains(t)).map(|(_, name)| *name);
    (find(BROWSERS), find(SYSTEMS))
}

/// Short device name for session lists, e.g. "Chrome di macOS".
pub fn device_label(ua: &str) -> String {
    match device_parts(ua) {
        (Some(browser), Some(system)) => format!("{browser} di {system}"),
        (Some(name), None) | (None, Some(name)) => name.into(),
        (None, None) => "Perangkat tidak dikenal".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_labels_name_browser_and_system() {
        let mac = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 Chrome/131.0 Safari/537.36";
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) Version/17.0 Mobile Safari/604.1";
        let edge = "Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 Chrome/131.0 Safari/537.36 Edg/131.0";
        for (ua, label) in [
            (mac, "Chrome di macOS"),
            (iphone, "Safari di iOS"),
            (edge, "Edge di Windows"),
            ("curl/8.0", "curl"),
            ("", "Perangkat tidak dikenal"),
        ] {
            assert_eq!(device_label(ua), label);
        }
    }

    #[test]
    fn missing_mmdb_degrades_gracefully_and_ua_parser_matches_common_clients() {
        let g = GeoIpAdapter::open_optional(None);
        assert!(!g.is_loaded());
        assert_eq!(g.lookup_str("127.0.0.1").unwrap().country.as_deref(), Some("LOCAL"));
        assert!(g.lookup_str("8.8.8.8").is_none());

        let ua = parse_user_agent(
            "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Mobile/15E148 Safari/604.1",
        );
        assert_eq!(ua.browser, "Safari");
        assert_eq!(ua.os, "iOS");
        assert_eq!(ua.device, "Mobile");
    }
}
