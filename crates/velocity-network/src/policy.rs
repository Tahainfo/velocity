//! Which destinations VELOCITY is allowed to talk to.
//!
//! By default only public internet addresses over http/https are allowed. A
//! URL pasted by a user, a browser extension or an extractor can otherwise be
//! used to make the app probe the LAN, the router admin page or cloud metadata
//! services (SSRF). Checks run on the initial URL, on every redirect hop, and
//! on every DNS answer (so a hostname cannot resolve to 127.0.0.1 later —
//! DNS rebinding).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::{Host, Url};

#[derive(Debug, Clone, Default)]
pub struct NetworkPolicy {
    /// Allow loopback / private / link-local targets. Only enabled by an
    /// explicit user setting or by tests/benchmarks against a local server.
    pub allow_private: bool,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct PolicyViolation(pub String);

impl NetworkPolicy {
    pub fn permissive_local() -> Self {
        Self {
            allow_private: true,
        }
    }

    pub fn check_url(&self, url: &Url) -> Result<(), PolicyViolation> {
        match url.scheme() {
            "http" | "https" => {}
            s => return Err(PolicyViolation(format!("scheme '{s}' is not allowed"))),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(PolicyViolation(
                "credentials embedded in URL are not allowed".into(),
            ));
        }
        match url.host() {
            None => Err(PolicyViolation("url has no host".into())),
            Some(Host::Ipv4(ip)) => self.check_ip(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => self.check_ip(IpAddr::V6(ip)),
            Some(Host::Domain(d)) => {
                let d = d.trim_end_matches('.').to_ascii_lowercase();
                if !self.allow_private && (d == "localhost" || d.ends_with(".localhost")) {
                    return Err(PolicyViolation(format!("host '{d}' is a local address")));
                }
                Ok(())
            }
        }
    }

    pub fn check_ip(&self, ip: IpAddr) -> Result<(), PolicyViolation> {
        if self.allow_private || is_public(ip) {
            Ok(())
        } else {
            Err(PolicyViolation(format!(
                "address {ip} is not a public internet address"
            )))
        }
    }

    pub fn parse_and_check(&self, s: &str) -> Result<Url, PolicyViolation> {
        let url = Url::parse(s.trim()).map_err(|e| PolicyViolation(format!("invalid url: {e}")))?;
        self.check_url(&url)?;
        Ok(url)
    }
}

pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            is_public_v6(v6)
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // 192.0.0.0/24
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // 198.18.0.0/15 benchmarking
        || o[0] >= 240) // reserved
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    !(ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (s[0] & 0xffc0) == 0xfe80 // link local fe80::/10
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0 && s[1] == 0 && s[2] == 0 && s[3] == 0 && s[4] == 0 && s[5] == 0))
    // ipv4-compatible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_destinations() {
        let p = NetworkPolicy::default();
        for bad in [
            "http://127.0.0.1/",
            "http://localhost:8080/x",
            "http://foo.localhost/",
            "http://10.0.0.5/",
            "http://192.168.1.1/admin",
            "http://172.20.0.1/",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://0.0.0.0/",
            "http://100.64.1.1/",
            "file:///etc/passwd",
            "ftp://example.com/x",
            "javascript:alert(1)",
            "https://user:pass@example.com/",
        ] {
            assert!(p.parse_and_check(bad).is_err(), "should block {bad}");
        }
        for ok in [
            "https://example.com/file.zip",
            "http://93.184.216.34/",
            "https://[2606:4700::1111]/",
        ] {
            assert!(p.parse_and_check(ok).is_ok(), "should allow {ok}");
        }
    }

    #[test]
    fn decimal_and_octal_ip_forms_are_normalized() {
        // url crate normalizes these to 127.0.0.1 per WHATWG, so they are caught.
        let p = NetworkPolicy::default();
        assert!(p.parse_and_check("http://2130706433/").is_err());
        assert!(p.parse_and_check("http://0x7f.1/").is_err());
        assert!(p.parse_and_check("http://0177.0.0.1/").is_err());
    }

    #[test]
    fn permissive_allows_local() {
        assert!(NetworkPolicy::permissive_local()
            .parse_and_check("http://127.0.0.1:9000/x")
            .is_ok());
        assert!(NetworkPolicy::permissive_local()
            .parse_and_check("file:///x")
            .is_err());
    }
}
