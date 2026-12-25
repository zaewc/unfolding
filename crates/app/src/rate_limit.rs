//! In-process request limits (#509): one token bucket per key (client IP or user).
//!
//! A bucket holds up to `burst` tokens and refills `burst` tokens per `window`; a
//! request takes one token, and an empty bucket answers `429 rate_limited` with
//! `Retry-After` (seconds until one token is back). Nothing about the key or the
//! request reaches the response or the logs.
//!
//! ponytail: the buckets live in this process's memory. With several API replicas
//! each keeps its own count (effective limit = replicas x burst) and a restart
//! forgets them; a shared store is the upgrade path once there is more than one.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;

/// `burst` requests at once, refilled evenly over `window`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub burst: u32,
    pub window: Duration,
}

impl Rule {
    pub const fn new(burst: u32, window_secs: u64) -> Self {
        Self {
            burst,
            window: Duration::from_secs(window_secs),
        }
    }

    /// `"<burst>/<window seconds>"`, both 1 to 86400, e.g. `"20/60"`.
    pub fn parse(value: &str) -> Option<Self> {
        let (burst, secs) = value.split_once('/')?;
        let in_range = |n: &u64| (1..=86_400).contains(n);
        let burst = burst.parse::<u64>().ok().filter(in_range)?;
        let secs = secs.parse::<u64>().ok().filter(in_range)?;
        Some(Self::new(u32::try_from(burst).ok()?, secs))
    }
}

pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Bound on tracked keys. At the bound a new key first sweeps out full buckets
/// (they carry no state; at most once a second, as the sweep is O(keys)). If none
/// can go, new keys share one overflow bucket: the limit fails closed for them,
/// and keys already tracked keep their own buckets.
const MAX_KEYS: usize = 100_000;

type Bucket = (f64, Instant);

struct Buckets<K> {
    keys: HashMap<K, Bucket>,
    overflow: Bucket,
    swept: Option<Instant>,
}

pub struct Limiter<K> {
    rule: Rule,
    clock: Clock,
    buckets: Mutex<Buckets<K>>,
}

impl<K: Hash + Eq> Limiter<K> {
    pub fn new(rule: Rule) -> Self {
        Self::with_clock(rule, Arc::new(Instant::now))
    }

    /// Never refuses in practice (u32::MAX per second): for tests of other behaviour.
    pub fn unlimited() -> Arc<Self> {
        Arc::new(Self::new(Rule {
            burst: u32::MAX,
            window: Duration::from_secs(1),
        }))
    }

    /// Tests pass a clock they can move forward instead of sleeping.
    pub fn with_clock(rule: Rule, clock: Clock) -> Self {
        Self {
            rule,
            buckets: Mutex::new(Buckets {
                keys: HashMap::new(),
                overflow: (f64::from(rule.burst), clock()),
                swept: None,
            }),
            clock,
        }
    }

    fn rate(&self) -> f64 {
        f64::from(self.rule.burst) / self.rule.window.as_secs_f64()
    }

    /// Tokens in a bucket last set to `tokens` at `at`.
    fn level(&self, (tokens, at): Bucket, now: Instant) -> f64 {
        let refill = now.saturating_duration_since(at).as_secs_f64() * self.rate();
        (tokens + refill).min(f64::from(self.rule.burst))
    }

    fn wait(&self, level: f64) -> Duration {
        Duration::from_secs_f64((1.0 - level) / self.rate())
    }

    /// Takes one token for `key`, or returns how long until one is available.
    pub fn check(&self, key: K) -> Result<(), Duration> {
        let full = f64::from(self.rule.burst);
        let mut guard = self.buckets.lock().unwrap_or_else(PoisonError::into_inner);
        // Read under the lock so stored timestamps never move backward.
        let now = (self.clock)();
        let buckets = &mut *guard;
        let known = buckets.keys.contains_key(&key);
        let due = buckets
            .swept
            .is_none_or(|at| now.saturating_duration_since(at) >= Duration::from_secs(1));
        if !known && buckets.keys.len() >= MAX_KEYS && due {
            buckets.swept = Some(now);
            buckets
                .keys
                .retain(|_, bucket| self.level(*bucket, now) < full);
        }
        let bucket = if known || buckets.keys.len() < MAX_KEYS {
            buckets.keys.entry(key).or_insert((full, now))
        } else {
            &mut buckets.overflow
        };
        let level = self.level(*bucket, now);
        if level < 1.0 {
            return Err(self.wait(level));
        }
        *bucket = (level - 1.0, now);
        Ok(())
    }
}

/// The client address used as a per-IP key: the TCP peer, never a forwarded
/// header. IPv6 is keyed by its /64, which one host usually holds whole.
/// Without connection info (tests, or a server started without it) every
/// request shares the unspecified address, which only makes the limit stricter.
pub struct ClientIp(pub IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map_or(IpAddr::from([0, 0, 0, 0]), |info| info.0.ip());
        Ok(Self(match ip {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(Ipv6Addr::from(v6.to_bits() & !u128::from(u64::MAX))),
            },
            v4 => v4,
        }))
    }
}

/// Limits per route group; every rule is configurable (see `config`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// `GET /auth/github/login` and `/callback`, per client IP.
    pub auth_per_ip: Rule,
    /// `POST /projects`, the repository list and the analysis start, per user (GitHub quota).
    pub github_per_user: Rule,
    /// `POST /documents` and `POST /documents/{id}/preview`, per user.
    pub documents_per_user: Rule,
    /// Failed `POST /webhooks/github` signatures, per client IP.
    pub webhook_failures_per_ip: Rule,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            auth_per_ip: Rule::new(20, 60),
            github_per_user: Rule::new(30, 60),
            documents_per_user: Rule::new(10, 60),
            webhook_failures_per_ip: Rule::new(10, 60),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter(burst: u32, secs: u64) -> (Limiter<u8>, Arc<Mutex<Instant>>) {
        let now = Arc::new(Mutex::new(Instant::now()));
        let clock = now.clone();
        let limiter = Limiter::with_clock(
            Rule::new(burst, secs),
            Arc::new(move || *clock.lock().unwrap()),
        );
        (limiter, now)
    }

    #[test]
    fn burst_then_refusal_with_wait_then_recovery() {
        let (limiter, now) = limiter(3, 60);
        for _ in 0..3 {
            assert_eq!(limiter.check(1), Ok(()));
        }
        let wait = limiter.check(1).unwrap_err();
        assert!(wait > Duration::from_secs(19) && wait <= Duration::from_secs(20));
        assert_eq!(limiter.check(2), Ok(()), "keys are independent");
        *now.lock().unwrap() += Duration::from_secs(60);
        for _ in 0..3 {
            assert_eq!(limiter.check(1), Ok(()));
        }
        assert!(
            limiter.check(1).is_err(),
            "a refill never exceeds the burst"
        );
    }

    #[test]
    fn past_the_key_bound_new_keys_share_one_bucket() {
        let (limiter, now) = limiter(1, 60);
        let limiter = Limiter::<u32>::with_clock(limiter.rule, limiter.clock);
        for key in 0..MAX_KEYS as u32 {
            assert_eq!(limiter.check(key), Ok(()));
        }
        // No bucket is full, so nothing is dropped: tracked keys stay limited
        // and new keys share the overflow bucket (fails closed).
        assert!(limiter.check(0).is_err());
        assert_eq!(limiter.check(u32::MAX), Ok(()));
        assert!(limiter.check(u32::MAX - 1).is_err());
        assert_eq!(limiter.buckets.lock().unwrap().keys.len(), MAX_KEYS);
        // Once buckets refill, a new key sweeps them out and gets its own.
        *now.lock().unwrap() += Duration::from_secs(60);
        assert_eq!(limiter.check(u32::MAX - 1), Ok(()));
        assert_eq!(limiter.buckets.lock().unwrap().keys.len(), 1);
    }

    #[test]
    fn rules_parse_only_bounded_pairs() {
        assert_eq!(Rule::parse("20/60"), Some(Rule::new(20, 60)));
        for bad in [
            "", "20", "0/60", "20/0", "-1/60", "20/86401", "a/b", "20/60/1",
        ] {
            assert_eq!(Rule::parse(bad), None, "{bad}");
        }
    }
}
