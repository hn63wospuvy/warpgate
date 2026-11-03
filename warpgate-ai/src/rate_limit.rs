//! In-memory sliding-window rate limit, keyed per user.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

pub struct RateLimiter {
    max: usize,
    window: Duration,
    hits: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
}

/// Keys are pruned once the map grows past this
const PRUNE_THRESHOLD: usize = 1024;

impl RateLimiter {
    pub fn new(max: usize, window: Duration) -> Self {
        Self {
            max,
            window,
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Records a hit and returns whether it is within the limit
    pub fn check(&self, key: Uuid) -> bool {
        self.check_at(key, Instant::now())
    }

    pub fn check_at(&self, key: Uuid, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(PoisonError::into_inner);
        let window = self.window;
        let expired = |t: &Instant| now.saturating_duration_since(*t) >= window;

        if hits.len() > PRUNE_THRESHOLD {
            hits.retain(|_, times| {
                times.retain(|t| !expired(t));
                !times.is_empty()
            });
        }

        let times = hits.entry(key).or_default();
        while times.front().is_some_and(expired) {
            times.pop_front();
        }
        if times.len() >= self.max {
            return false;
        }
        times.push_back(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_per_key_within_the_window() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let t0 = Instant::now();
        for i in 0..3 {
            assert!(limiter.check_at(a, t0 + Duration::from_secs(i)));
        }
        assert!(!limiter.check_at(a, t0 + Duration::from_secs(10)));
        // other users are not affected
        assert!(limiter.check_at(b, t0 + Duration::from_secs(10)));
        // the oldest hit leaves the window
        assert!(limiter.check_at(a, t0 + Duration::from_secs(60)));
        assert!(!limiter.check_at(a, t0 + Duration::from_secs(60)));
        assert!(limiter.check_at(a, t0 + Duration::from_secs(62)));
    }

    #[test]
    fn rejected_hits_do_not_extend_the_block() {
        let limiter = RateLimiter::new(1, Duration::from_secs(10));
        let key = Uuid::new_v4();
        let t0 = Instant::now();
        assert!(limiter.check_at(key, t0));
        for i in 1..10 {
            assert!(!limiter.check_at(key, t0 + Duration::from_secs(i)));
        }
        assert!(limiter.check_at(key, t0 + Duration::from_secs(10)));
    }

    #[test]
    fn idle_keys_are_pruned() {
        let limiter = RateLimiter::new(1, Duration::from_secs(1));
        let t0 = Instant::now();
        for _ in 0..=PRUNE_THRESHOLD {
            limiter.check_at(Uuid::new_v4(), t0);
        }
        limiter.check_at(Uuid::new_v4(), t0 + Duration::from_secs(5));
        assert_eq!(limiter.hits.lock().unwrap().len(), 1);
    }
}
