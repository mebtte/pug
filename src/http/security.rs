use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use super::ApiError;
use axum::{
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use ipnet::IpNet;

pub async fn headers(req: Request, next: Next) -> Response {
    // The same-origin frontend sends this header. Cross-origin scripts require CORS preflight.
    if !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        && (req
            .headers()
            .get("x-pug-request")
            .and_then(|v| v.to_str().ok())
            != Some("1")
            || req
                .headers()
                .get("sec-fetch-site")
                .is_some_and(|h| h == "cross-site"))
    {
        return ApiError(StatusCode::FORBIDDEN, "请求来源校验失败").into_response();
    }
    let mut res = next.run(req).await;
    for (k, v) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        (
            "content-security-policy",
            "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; frame-ancestors 'none'; object-src 'none'; base-uri 'self'; form-action 'self'",
        ),
    ] {
        res.headers_mut().insert(k, HeaderValue::from_static(v));
    }
    res
}

pub fn client(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> (IpAddr, bool) {
    let is_trusted = |addr: IpAddr| trusted.iter().any(|net| net.contains(&addr));
    let forwarded_tls = is_trusted(peer)
        && headers
            .get("x-forwarded-proto")
            .is_some_and(|v| v == "https");
    let tls = forwarded_tls
        || headers
            .get("origin")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("https://"));
    let mut addr = peer;
    // Only walk hops appended by explicitly trusted proxies, from right to left.
    for header in headers.get_all("x-forwarded-for").iter().rev() {
        let Ok(chain) = header.to_str() else {
            return (addr, tls);
        };
        for value in chain.rsplit(',') {
            if !is_trusted(addr) {
                return (addr, tls);
            }
            let Ok(next) = value.trim().parse() else {
                return (addr, tls);
            };
            addr = next;
        }
    }
    (addr, tls)
}

#[derive(Debug, PartialEq)]
pub enum Attempt {
    Allowed,
    FirstBlocked,
    Blocked,
}

#[derive(Default)]
pub struct LoginLimit(Mutex<HashMap<IpAddr, (u32, Instant)>>);
impl LoginLimit {
    pub fn check(&self, addr: IpAddr) -> Attempt {
        let mut attempts = self.0.lock().unwrap();
        attempts.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(60));
        if attempts.len() >= 4096 && !attempts.contains_key(&addr) {
            return Attempt::Blocked;
        }
        let (count, _) = attempts.entry(addr).or_insert_with(|| (0, Instant::now()));
        *count = count.saturating_add(1);
        // Emit one rate limit event per window. Repeated blocked requests
        // must stay cheap, including while a client floods the login route.
        match *count {
            1..=10 => Attempt::Allowed,
            11 => Attempt::FirstBlocked,
            _ => Attempt::Blocked,
        }
    }
    pub fn clear(&self, addr: IpAddr) {
        self.0.lock().unwrap().remove(&addr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trust_only_known_hops() {
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            "1.2.3.4, 198.51.100.5, 10.0.0.1".parse().unwrap(),
        );
        h.insert("x-forwarded-proto", "https".parse().unwrap());
        let peer = "127.0.0.1".parse().unwrap();
        assert_eq!(client(peer, &h, &[]), (peer, false));
        let nets = [
            "127.0.0.1/32".parse().unwrap(),
            "10.0.0.0/8".parse().unwrap(),
        ];
        assert_eq!(
            client(peer, &h, &nets),
            ("198.51.100.5".parse().unwrap(), true)
        );
        h.append("x-forwarded-for", "203.0.113.9".parse().unwrap());
        assert_eq!(
            client(peer, &h, &nets).0,
            "203.0.113.9".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn limit_resets_on_success() {
        let ip = "127.0.0.1".parse().unwrap();
        let limit = LoginLimit::default();
        for _ in 0..10 {
            assert_eq!(limit.check(ip), Attempt::Allowed);
        }
        assert_eq!(limit.check(ip), Attempt::FirstBlocked);
        assert_eq!(limit.check(ip), Attempt::Blocked);
        limit.clear(ip);
        assert_eq!(limit.check(ip), Attempt::Allowed);
    }
}
