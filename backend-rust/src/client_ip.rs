use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

pub fn resolve(headers: &HeaderMap, remote_addr: SocketAddr, trust_proxy: bool) -> IpAddr {
    if trust_proxy && let Some(ip) = forwarded_ip(headers) {
        return ip;
    }
    remote_addr.ip()
}

fn forwarded_ip(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .and_then(|value| value.trim().parse().ok())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse().ok())
        })
}

#[cfg(test)]
mod tests {
    use super::resolve;
    use axum::http::{HeaderMap, HeaderValue};
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    #[test]
    fn forwarded_headers_are_only_used_for_trusted_proxies() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.7"));
        let remote = SocketAddr::from(([127, 0, 0, 1], 1234));
        assert_eq!(resolve(&headers, remote, false), remote.ip());
        assert_eq!(
            resolve(&headers, remote, true),
            IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))
        );
    }
}
