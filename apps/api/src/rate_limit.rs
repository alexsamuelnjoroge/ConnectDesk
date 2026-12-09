//! Per-IP rate limiting for the login and account endpoints.
//!
//! In-process token buckets (CLAUDE.md rule 12: no Redis until measured
//! need). With several API instances each enforces its own limits, which
//! is acceptable: the per-email login lockout is in the database.
//!
//! Limits are deliberately generous: many small offices put every staff
//! member behind one NAT address. They stop scripted abuse (credential
//! stuffing, email bombing, hashing load), not a busy office.
//!
//! The client address comes from [`ClientAddr`]: behind a proxy, set
//! `TRUSTED_PROXIES`, or every request shares the proxy's budget.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use connectdesk_application::AppError;

use crate::client_ip::ClientAddr;
use crate::error::ApiError;

/// A group of endpoints sharing one budget per client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Policy {
    /// `POST /auth/login`
    Login,
    /// `POST /auth/signup`
    Signup,
    /// Endpoints that email someone on request: password reset, resending
    /// verification.
    EmailRequest,
    /// `POST /invitations` (emails the invitee).
    Invite,
    /// Redeeming emailed links: verify email, confirm reset, preview and
    /// accept invitations.
    TokenRedeem,
}

/// Up to `burst` requests at once, refilled evenly over `per`.
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    pub burst: u32,
    pub per: Duration,
}

impl Limit {
    pub const fn new(burst: u32, per: Duration) -> Self {
        Self { burst, per }
    }

    fn tokens_per_sec(self) -> f64 {
        f64::from(self.burst) / self.per.as_secs_f64().max(f64::EPSILON)
    }
}

#[derive(Debug, Clone)]
pub struct RateLimits {
    pub login: Limit,
    pub signup: Limit,
    pub email_request: Limit,
    pub invite: Limit,
    pub token_redeem: Limit,
}

impl Default for RateLimits {
    fn default() -> Self {
        const MIN: u64 = 60;
        Self {
            login: Limit::new(20, Duration::from_secs(5 * MIN)),
            signup: Limit::new(10, Duration::from_secs(60 * MIN)),
            email_request: Limit::new(5, Duration::from_secs(15 * MIN)),
            invite: Limit::new(50, Duration::from_secs(60 * MIN)),
            token_redeem: Limit::new(30, Duration::from_secs(15 * MIN)),
        }
    }
}

impl RateLimits {
    fn get(&self, policy: Policy) -> Limit {
        match policy {
            Policy::Login => self.login,
            Policy::Signup => self.signup,
            Policy::EmailRequest => self.email_request,
            Policy::Invite => self.invite,
            Policy::TokenRedeem => self.token_redeem,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// Above this many tracked clients, idle buckets are dropped.
const PRUNE_AT: usize = 50_000;
/// Never track more than this many: past it, unknown clients pass
/// unlimited rather than letting an attacker with many addresses grow
/// memory without bound. (The per-email lockout still applies.)
const HARD_CAP: usize = 200_000;

#[derive(Clone)]
pub struct RateLimiter {
    limits: Arc<RateLimits>,
    buckets: Arc<Mutex<HashMap<(Policy, IpAddr), Bucket>>>,
}

impl RateLimiter {
    pub fn new(limits: RateLimits) -> Self {
        Self {
            limits: Arc::new(limits),
            buckets: Arc::default(),
        }
    }

    /// Takes one request from the client's budget, or says how long until
    /// the next one is allowed.
    pub fn check(&self, policy: Policy, ip: IpAddr, now: Instant) -> Result<(), Duration> {
        let limit = self.limits.get(policy);
        let rate = limit.tokens_per_sec();
        let burst = f64::from(limit.burst);
        let key = (policy, client_key(ip));

        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if !buckets.contains_key(&key) && buckets.len() >= PRUNE_AT {
            let limits = &self.limits;
            buckets.retain(|(p, _), b| {
                refilled(b, limits.get(*p), now) < f64::from(limits.get(*p).burst)
            });
            if buckets.len() >= HARD_CAP {
                return Ok(());
            }
        }
        let bucket = buckets.entry(key).or_insert(Bucket {
            tokens: burst,
            updated: now,
        });
        bucket.tokens = refilled(bucket, limit, now);
        bucket.updated = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            Err(Duration::from_secs_f64((1.0 - bucket.tokens) / rate))
        }
    }
}

fn refilled(bucket: &Bucket, limit: Limit, now: Instant) -> f64 {
    let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
    (bucket.tokens + elapsed * limit.tokens_per_sec()).min(f64::from(limit.burst))
}

/// IPv4 addresses count individually; IPv6 by /64, the block a single
/// home or office usually gets.
fn client_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let mut segments = v6.segments();
            segments[4..].fill(0);
            IpAddr::from(segments)
        }
        v4 => v4,
    }
}

/// Middleware: applies `policy` to the route it wraps. Requests without a
/// client address (only in-process tests) are not limited.
pub async fn limit(
    State((limiter, policy)): State<(RateLimiter, Policy)>,
    request: Request,
    next: Next,
) -> Response {
    let ip = request
        .extensions()
        .get::<ClientAddr>()
        .map(|ClientAddr(ip)| *ip);
    if let Some(ip) = ip
        && let Err(retry_after) = limiter.check(policy, ip, Instant::now())
    {
        tracing::warn!(?policy, "rate limited");
        return ApiError::from(AppError::RateLimited { retry_after }).into_response();
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter(burst: u32, per_secs: u64) -> RateLimiter {
        let l = Limit::new(burst, Duration::from_secs(per_secs));
        RateLimiter::new(RateLimits {
            login: l,
            signup: l,
            email_request: l,
            invite: l,
            token_redeem: l,
        })
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn allows_a_burst_then_refills_steadily() {
        let rl = limiter(3, 30); // one token every 10 s
        let t0 = Instant::now();
        let a = ip("203.0.113.7");
        for _ in 0..3 {
            assert!(rl.check(Policy::Login, a, t0).is_ok());
        }
        let wait = rl.check(Policy::Login, a, t0).unwrap_err();
        assert!(wait > Duration::from_secs(9) && wait <= Duration::from_secs(10));

        assert!(
            rl.check(Policy::Login, a, t0 + Duration::from_secs(5))
                .is_err()
        );
        assert!(
            rl.check(Policy::Login, a, t0 + Duration::from_secs(10))
                .is_ok()
        );
        assert!(
            rl.check(Policy::Login, a, t0 + Duration::from_secs(10))
                .is_err()
        );
        // Long idle: back to a full burst, never more.
        let later = t0 + Duration::from_secs(3600);
        for _ in 0..3 {
            assert!(rl.check(Policy::Login, a, later).is_ok());
        }
        assert!(rl.check(Policy::Login, a, later).is_err());
    }

    #[test]
    fn clients_and_policies_have_separate_budgets() {
        let rl = limiter(1, 60);
        let t0 = Instant::now();
        assert!(rl.check(Policy::Login, ip("203.0.113.7"), t0).is_ok());
        assert!(rl.check(Policy::Login, ip("203.0.113.7"), t0).is_err());
        assert!(rl.check(Policy::Login, ip("203.0.113.8"), t0).is_ok());
        assert!(rl.check(Policy::Signup, ip("203.0.113.7"), t0).is_ok());
    }

    #[test]
    fn ipv6_clients_are_grouped_by_slash_64() {
        let rl = limiter(1, 60);
        let t0 = Instant::now();
        assert!(rl.check(Policy::Login, ip("2001:db8:1:2::1"), t0).is_ok());
        assert!(
            rl.check(Policy::Login, ip("2001:db8:1:2:ffff::9"), t0)
                .is_err()
        );
        assert!(rl.check(Policy::Login, ip("2001:db8:1:3::1"), t0).is_ok());
        // IPv4-mapped IPv6 is the same client as plain IPv4.
        assert!(rl.check(Policy::Signup, ip("198.51.100.1"), t0).is_ok());
        assert!(
            rl.check(Policy::Signup, ip("::ffff:198.51.100.1"), t0)
                .is_err()
        );
    }
}
