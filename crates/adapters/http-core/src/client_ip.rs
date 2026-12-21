//! L1 `TrustedProxy`: extract real client IP only when peer IP falls within trusted proxy CIDRs.

use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientIp(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cidr {
    network: IpAddr,
    prefix: u8,
}

impl Cidr {
    pub fn parse(s: &str) -> Option<Self> {
        let (addr_s, prefix_s) = s.trim().split_once('/')?;
        let network: IpAddr = addr_s.parse().ok()?;
        let prefix: u8 = prefix_s.parse().ok()?;
        let max_bits = match network {
            IpAddr::V4(_) => 32,
            IpAddr::V6(_) => 128,
        };
        if prefix > max_bits {
            return None;
        }
        Some(Self { network, prefix })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        match (self.network, ip) {
            (IpAddr::V4(net), IpAddr::V4(addr)) => {
                if self.prefix == 0 {
                    return true;
                }
                let mask = u32::MAX << (32 - self.prefix);
                (u32::from(net) & mask) == (u32::from(addr) & mask)
            }
            (IpAddr::V6(net), IpAddr::V6(addr)) => {
                if self.prefix == 0 {
                    return true;
                }
                let mask = u128::MAX << (128 - self.prefix);
                (u128::from(net) & mask) == (u128::from(addr) & mask)
            }
            _ => false,
        }
    }
}

pub fn resolve_client_ip(
    peer_ip: IpAddr,
    xff_header: Option<&str>,
    trusted_proxies: &[Cidr],
) -> ClientIp {
    let trusted = trusted_proxies.iter().any(|c| c.contains(peer_ip));
    if trusted
        && let Some(xff) = xff_header
        && let Some(first) = xff.split(',').next().map(str::trim)
        && first.parse::<IpAddr>().is_ok()
    {
        return ClientIp(first.to_string());
    }
    ClientIp(peer_ip.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_xff_only_from_trusted_proxy() {
        let trusted = vec![Cidr::parse("10.0.0.0/8").unwrap()];
        let untrusted_peer: IpAddr = "203.0.113.5".parse().unwrap();
        let trusted_peer: IpAddr = "10.1.2.3".parse().unwrap();

        assert_eq!(
            resolve_client_ip(untrusted_peer, Some("1.2.3.4"), &trusted).0,
            "203.0.113.5"
        );
        assert_eq!(
            resolve_client_ip(trusted_peer, Some("198.51.100.7, 10.1.2.3"), &trusted).0,
            "198.51.100.7"
        );
    }
}
