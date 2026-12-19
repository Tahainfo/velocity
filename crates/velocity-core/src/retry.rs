//! Exponential backoff with full jitter.

use rand::Rng;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetryPolicy {
    /// Consecutive failed attempts (without progress) before a worker gives up.
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    /// Upper bound for server-provided Retry-After.
    pub max_retry_after_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 8,
            base_delay_ms: 250,
            max_delay_ms: 30_000,
            max_retry_after_ms: 120_000,
        }
    }
}

impl RetryPolicy {
    /// Deterministic upper bound for attempt `n` (0-based).
    pub fn ceiling(&self, attempt: u32) -> Duration {
        let exp = self.base_delay_ms.saturating_mul(1u64 << attempt.min(20));
        Duration::from_millis(exp.min(self.max_delay_ms))
    }

    /// "Full jitter" delay: uniform in [ceiling/2, ceiling]. Keeping half the
    /// ceiling as a floor avoids hammering while still de-synchronizing workers.
    pub fn delay(&self, attempt: u32, retry_after_ms: Option<u64>) -> Duration {
        if let Some(ra) = retry_after_ms {
            let ra = ra.min(self.max_retry_after_ms);
            // add up to 20% jitter on top so many workers do not wake together
            let jitter = rand::thread_rng().gen_range(0..=ra / 5 + 1);
            return Duration::from_millis(ra + jitter);
        }
        let ceil = self.ceiling(attempt).as_millis() as u64;
        let lo = ceil / 2;
        Duration::from_millis(rand::thread_rng().gen_range(lo..=ceil.max(lo)))
    }
}

/// Parse an HTTP `Retry-After` header given in delta-seconds. HTTP-date form
/// is rare for downloads; it is treated as absent (falls back to backoff).
pub fn parse_retry_after(value: &str) -> Option<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(|s| s.saturating_mul(1000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_grow_and_cap() {
        let p = RetryPolicy::default();
        assert_eq!(p.ceiling(0), Duration::from_millis(250));
        assert_eq!(p.ceiling(3), Duration::from_millis(2000));
        assert_eq!(p.ceiling(30), Duration::from_millis(30_000));
        for a in 0..10 {
            let d = p.delay(a, None);
            assert!(d <= p.ceiling(a) && d >= p.ceiling(a) / 2);
        }
    }

    #[test]
    fn retry_after_is_capped() {
        let p = RetryPolicy::default();
        let d = p.delay(0, Some(10_000_000));
        assert!(d.as_millis() as u64 <= p.max_retry_after_ms * 6 / 5 + 1);
        assert_eq!(parse_retry_after(" 7 "), Some(7000));
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), None);
    }
}
