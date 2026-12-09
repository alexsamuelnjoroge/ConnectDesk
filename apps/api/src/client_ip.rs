//! The client's real IP address, when requests arrive through proxies we
//! trust (the Next.js server's `/api` rewrite, a load balancer).
//!
//! The TCP peer is used unless it is a trusted proxy; then the address is
//! taken from `X-Forwarded-For`, reading right to left and skipping
//! trusted proxies. Entries further left were written by the client itself
//! and could be forged, so they are never preferred over the first
//! untrusted hop.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::Response;

/// The resolved client address, stored in request extensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddr(pub IpAddr);

pub fn resolve(peer: IpAddr, headers: &HeaderMap, trusted: &[IpAddr]) -> IpAddr {
    let is_trusted = |ip: &IpAddr| trusted.contains(&ip.to_canonical());
    if !is_trusted(&peer) {
        return peer;
    }
    let hops: Vec<IpAddr> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|s| s.trim().parse::<IpAddr>().ok())
        .collect();
    hops.iter()
        .rev()
        .find(|ip| !is_trusted(ip))
        .or_else(|| hops.first())
        .copied()
        .unwrap_or(peer)
}

/// Middleware: records [`ClientAddr`] for later extractors and layers.
/// Without a TCP peer (in-process tests) nothing is recorded.
pub async fn record(
    State(trusted): State<Arc<[IpAddr]>>,
    mut request: Request,
    next: Next,
) -> Response {
    if let Some(ConnectInfo(peer)) = request.extensions().get::<ConnectInfo<SocketAddr>>() {
        let ip = resolve(peer.ip(), request.headers(), &trusted);
        request.extensions_mut().insert(ClientAddr(ip));
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn xff(values: &[&str]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for v in values {
            h.append("x-forwarded-for", v.parse().unwrap());
        }
        h
    }

    const LOCAL: [&str; 2] = ["127.0.0.1", "::1"];

    fn trusted() -> Vec<IpAddr> {
        LOCAL.iter().map(|s| ip(s)).collect()
    }

    #[test]
    fn untrusted_peers_are_taken_at_their_word() {
        let h = xff(&["198.51.100.9"]);
        assert_eq!(
            resolve(ip("203.0.113.7"), &h, &trusted()),
            ip("203.0.113.7")
        );
    }

    #[test]
    fn trusted_proxies_pass_on_the_nearest_untrusted_hop() {
        // Client forged the first entry; the proxy appended the real one.
        let h = xff(&["10.9.9.9, 203.0.113.7"]);
        assert_eq!(resolve(ip("127.0.0.1"), &h, &trusted()), ip("203.0.113.7"));
        // Chains of trusted proxies are skipped, across header lines too.
        let h = xff(&["203.0.113.7", "::1"]);
        assert_eq!(resolve(ip("::1"), &h, &trusted()), ip("203.0.113.7"));
        // IPv4-mapped IPv6 loopback is still loopback.
        let h = xff(&["203.0.113.7"]);
        assert_eq!(
            resolve(ip("::ffff:127.0.0.1"), &h, &trusted()),
            ip("203.0.113.7")
        );
    }

    #[test]
    fn falls_back_sensibly() {
        // No header: the proxy itself is the client (e.g. local tooling).
        assert_eq!(
            resolve(ip("127.0.0.1"), &HeaderMap::new(), &trusted()),
            ip("127.0.0.1")
        );
        // Garbage is ignored.
        let h = xff(&["not-an-ip, 203.0.113.7"]);
        assert_eq!(resolve(ip("127.0.0.1"), &h, &trusted()), ip("203.0.113.7"));
        // Every hop trusted: the original client was local.
        let h = xff(&["127.0.0.1"]);
        assert_eq!(resolve(ip("127.0.0.1"), &h, &trusted()), ip("127.0.0.1"));
    }
}
