//! Anti-SSRF validator blocking non-HTTP(S) schemes, loopback, private, link-local,
//! and cloud metadata endpoints (`169.254.169.254`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use kernel::KernelError;
use url::{Host, Url};

pub fn validate_external_url(raw: &str) -> Result<Url, KernelError> {
    let parsed = Url::parse(raw)
        .map_err(|e| KernelError::Validation(format!("URL eksternal tidak valid: {e}")))?;

    match parsed.scheme() {
        "https" | "http" => {}
        other => {
            return Err(KernelError::Validation(format!(
                "skema URL '{other}' ditolak (hanya http/https)"
            )));
        }
    }

    match parsed.host() {
        Some(Host::Ipv4(ip)) if is_forbidden_v4(ip) => Err(KernelError::Forbidden(format!(
            "SSRF guard menolak IP privat/lokal/metadata: {ip}"
        ))),
        Some(Host::Ipv6(ip)) if is_forbidden_v6(ip) => Err(KernelError::Forbidden(format!(
            "SSRF guard menolak IPv6 privat/lokal: {ip}"
        ))),
        Some(Host::Domain(dom)) => {
            let lower = dom.to_ascii_lowercase();
            if lower == "localhost"
                || lower.ends_with(".local")
                || lower.ends_with(".internal")
                || lower == "metadata.google.internal"
            {
                return Err(KernelError::Forbidden(format!(
                    "SSRF guard menolak host internal: {dom}"
                )));
            }
            if let Ok(ip) = lower.parse::<IpAddr>() {
                match ip {
                    IpAddr::V4(v4) if is_forbidden_v4(v4) => {
                        return Err(KernelError::Forbidden(format!("SSRF guard menolak IP: {v4}")));
                    }
                    IpAddr::V6(v6) if is_forbidden_v6(v6) => {
                        return Err(KernelError::Forbidden(format!("SSRF guard menolak IP: {v6}")));
                    }
                    _ => {}
                }
            }
            Ok(parsed)
        }
        Some(_) => Ok(parsed),
        None => Err(KernelError::Validation("URL tidak memiliki host".into())),
    }
}

fn is_forbidden_v4(ip: Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
}

fn is_forbidden_v6(ip: Ipv6Addr) -> bool {
    ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || ip.is_unique_local()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssrf_guard_blocks_internal_and_allows_public_https() {
        assert!(validate_external_url("http://127.0.0.1:8080/health").is_err());
        assert!(validate_external_url("http://169.254.169.254/latest/meta-data/").is_err());
        assert!(validate_external_url("http://10.0.0.5/api").is_err());
        assert!(validate_external_url("http://localhost/admin").is_err());
        assert!(validate_external_url("http://metadata.google.internal/").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("https://api.bmkg.go.id/publik/prakiraan-cuaca").is_ok());
    }
}
