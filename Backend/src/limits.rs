//! Per-client request limits: token buckets keyed by the client address
//! Caddy puts in `X-Forwarded-For`. Legitimate clients stay far below them;
//! they keep one address from exhausting the server, the GitHub release
//! token or the email quota.

use crate::error::ApiError;
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Every request.
    General,
    /// Sign-in requests other than email codes.
    SignIn,
    /// Requests that send an email with a sign-in code.
    EmailCode,
    IssueReport,
    /// A copy sends one a day; many phones of a carrier can share an address.
    UsageMark,
    /// Allow a page with all 60 pictures, then pace further bucket reads.
    ShareImage,
}

impl Rule {
    /// Burst size and tokens regained per second.
    fn bucket(self) -> (f64, f64) {
        match self {
            Self::General => (200.0, 10.0),
            Self::ShareImage => (60.0, 2.0),
            Self::SignIn => (30.0, 0.5),
            Self::IssueReport => (3.0, 3.0 / 3600.0),
            Self::UsageMark => (60.0, 1.0 / 60.0),
            Self::EmailCode => (5.0, 5.0 / 3600.0),
        }
    }

    fn for_request(method: &Method, path: &str) -> &'static [Rule] {
        if *method == Method::POST && path == "/v1/issues" {
            &[Self::General, Self::IssueReport]
        } else if *method == Method::POST && path == "/v1/usage" {
            &[Self::General, Self::UsageMark]
        } else if *method == Method::POST && path == "/v1/auth/email/start" {
            &[Self::General, Self::SignIn, Self::EmailCode]
        } else if path.starts_with("/s/") && path.contains("/images/") {
            &[Self::General, Self::ShareImage]
        } else if path.starts_with("/v1/auth/") || path.starts_with("/v1/account/identities") {
            &[Self::General, Self::SignIn]
        } else {
            &[Self::General]
        }
    }
}

struct Bucket {
    tokens: f64,
    updated: Instant,
}

/// Entries kept before the oldest full buckets are dropped; a full bucket
/// carries no state.
const MAX_ENTRIES: usize = 100_000;
const SWEEP_INTERVAL: Duration = Duration::from_secs(60);

pub struct RateLimiter {
    state: Mutex<State>,
}

struct State {
    buckets: HashMap<(Rule, IpAddr), Bucket>,
    swept: Instant,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self { state: Mutex::new(State { buckets: HashMap::new(), swept: Instant::now() }) }
    }
}

impl RateLimiter {
    /// Takes one token from each rule's bucket, or returns how long to wait
    /// when any of them is empty. A refused request takes no tokens.
    pub fn check(&self, rules: &[Rule], client: IpAddr, now: Instant) -> Result<(), Duration> {
        let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if now.saturating_duration_since(state.swept) >= SWEEP_INTERVAL || state.buckets.len() > MAX_ENTRIES {
            state.sweep(now);
        }
        let mut wait = Duration::ZERO;
        for rule in rules {
            let (capacity, rate) = rule.bucket();
            let bucket = state.buckets.entry((*rule, client)).or_insert(Bucket { tokens: capacity, updated: now });
            let elapsed = now.saturating_duration_since(bucket.updated).as_secs_f64();
            bucket.tokens = (bucket.tokens + elapsed * rate).min(capacity);
            bucket.updated = now;
            if bucket.tokens < 1.0 {
                wait = wait.max(Duration::from_secs_f64((1.0 - bucket.tokens) / rate));
            }
        }
        if wait > Duration::ZERO {
            return Err(wait);
        }
        for rule in rules {
            if let Some(bucket) = state.buckets.get_mut(&(*rule, client)) {
                bucket.tokens -= 1.0;
            }
        }
        Ok(())
    }
}

impl State {
    fn sweep(&mut self, now: Instant) {
        self.swept = now;
        self.buckets.retain(|(rule, _), bucket| {
            let (capacity, rate) = rule.bucket();
            bucket.tokens + now.saturating_duration_since(bucket.updated).as_secs_f64() * rate < capacity
        });
        // Many addresses at once: forget them all rather than grow.
        if self.buckets.len() > MAX_ENTRIES {
            self.buckets.clear();
        }
    }
}

/// The client address Caddy appends last to `X-Forwarded-For`; IPv6
/// clients count by their /64 network, which one host usually holds whole.
/// Requests that did not pass Caddy have none: the port listens only on the
/// host's loopback, so they come from the host itself and its tests.
pub fn client_address(headers: &HeaderMap) -> Option<IpAddr> {
    let address = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|part| part.trim().parse::<IpAddr>().ok())
        .next_back();
    Some(match address? {
        IpAddr::V6(address) => match address.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6((u128::from(address) & (u128::MAX << 64)).into()),
        },
        address => address,
    })
}

pub async fn limit(limiter: std::sync::Arc<RateLimiter>, request: Request, next: Next) -> Response {
    let rules = Rule::for_request(request.method(), request.uri().path());
    let Some(client) = client_address(request.headers()) else { return next.run(request).await };
    match limiter.check(rules, client, Instant::now()) {
        Ok(()) => next.run(request).await,
        Err(wait) => {
            let mut response = ApiError::status(429, "Too many requests; try again later").into_response();
            let seconds = wait.as_secs().max(1);
            if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
            response
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(forwarded: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_str(forwarded).unwrap());
        headers
    }

    #[test]
    fn reads_the_address_caddy_appends_last() {
        let address = |text: &str| Some(text.parse::<IpAddr>().unwrap());
        assert_eq!(client_address(&headers("203.0.113.9")), address("203.0.113.9"));
        assert_eq!(client_address(&headers("10.0.0.1, 203.0.113.9")), address("203.0.113.9"));
        assert_eq!(client_address(&headers("::ffff:203.0.113.9")), address("203.0.113.9"));
        assert_eq!(client_address(&headers("2001:db8:1:2:3:4:5:6")), address("2001:db8:1:2::"));
        assert_eq!(client_address(&headers("unknown")), None);
        assert_eq!(client_address(&HeaderMap::new()), None);
    }

    #[test]
    fn one_full_easel_fits_before_picture_reads_are_throttled() {
        let limiter = RateLimiter::default();
        let client = "203.0.113.9".parse().unwrap();
        let start = Instant::now();
        let path = "/s/AbCdEfGh12/images/p.png";
        let rules = Rule::for_request(&Method::GET, path);
        for _ in 0..60 {
            limiter.check(rules, client, start).unwrap();
        }
        assert!(limiter.check(Rule::for_request(&Method::HEAD, path), client, start).is_err());
        assert!(limiter.check(Rule::for_request(&Method::GET, "/s/AbCdEfGh12"), client, start).is_ok());
        assert!(limiter.check(rules, client, start + Duration::from_millis(500)).is_ok());
    }

    #[test]
    fn reports_do_not_spend_the_sign_in_mail_quota() {
        let limiter = RateLimiter::default();
        let client = "203.0.113.5".parse().unwrap();
        let now = Instant::now();
        let report = Rule::for_request(&Method::POST, "/v1/issues");
        for _ in 0..3 {
            limiter.check(report, client, now).unwrap();
        }
        assert!(limiter.check(report, client, now).is_err());
        assert!(limiter.check(Rule::for_request(&Method::POST, "/v1/auth/email/start"), client, now).is_ok());
    }

    #[test]
    fn email_codes_stop_after_five_and_come_back_over_the_hour() {
        let limiter = RateLimiter::default();
        let client: IpAddr = "203.0.113.9".parse().unwrap();
        let other: IpAddr = "203.0.113.10".parse().unwrap();
        let rules = Rule::for_request(&Method::POST, "/v1/auth/email/start");
        let start = Instant::now();
        for _ in 0..5 {
            assert!(limiter.check(rules, client, start).is_ok());
        }
        let wait = limiter.check(rules, client, start).unwrap_err();
        assert!(wait > Duration::from_secs(700) && wait <= Duration::from_secs(720), "{wait:?}");
        assert!(limiter.check(rules, other, start).is_ok(), "other clients keep their own buckets");
        assert!(limiter.check(rules, client, start + Duration::from_secs(720)).is_ok());
    }

    #[test]
    fn a_refused_request_takes_no_tokens() {
        let limiter = RateLimiter::default();
        let client: IpAddr = "203.0.113.9".parse().unwrap();
        let email = Rule::for_request(&Method::POST, "/v1/auth/email/start");
        let sync = Rule::for_request(&Method::POST, "/v1/sync/pull");
        let start = Instant::now();
        for _ in 0..5 {
            limiter.check(email, client, start).unwrap();
        }
        for _ in 0..100 {
            assert!(limiter.check(email, client, start).is_err());
        }
        // 5 of 200 general tokens spent; refusals took none.
        for _ in 0..195 {
            assert!(limiter.check(sync, client, start).is_ok());
        }
        assert!(limiter.check(sync, client, start).is_err());
        assert!(limiter.check(sync, client, start + Duration::from_millis(100)).is_ok());
    }

    #[test]
    fn full_buckets_are_forgotten() {
        let limiter = RateLimiter::default();
        let rules = Rule::for_request(&Method::GET, "/health");
        let start = Instant::now();
        limiter.check(rules, "203.0.113.9".parse().unwrap(), start).unwrap();
        limiter.check(rules, "203.0.113.10".parse().unwrap(), start + SWEEP_INTERVAL).unwrap();
        assert_eq!(limiter.state.lock().unwrap().buckets.len(), 1);
    }
}
