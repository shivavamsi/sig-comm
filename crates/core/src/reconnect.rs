//! How long to wait before the next connection attempt.

use std::time::{Duration, SystemTime};

pub const LONGEST_RECONNECT_WAIT: Duration = Duration::from_secs(60);
/// A connection that lasted this long was a working one, so the waits start over.
pub const STABLE_CONNECTION_TIME: Duration = Duration::from_secs(60);
/// The shortest wait reaches the longest one well before this many failures.
const MOST_DOUBLINGS: u32 = 6;

/// Waits that double with each failure in a row, each drawn from the upper half of its range so
/// that many clients do not return at once.
#[derive(Debug, Default)]
pub struct Backoff {
    failures: u32,
}

impl Backoff {
    /// `random` is any uniformly drawn number. From one second, the wait grows to a minute.
    pub fn next_wait(&mut self, random: u64) -> Duration {
        let doubled = Duration::from_secs(2 << self.failures.min(MOST_DOUBLINGS));
        let longest = doubled.min(LONGEST_RECONNECT_WAIT);
        self.failures = self.failures.saturating_add(1);
        let shortest = longest / 2;
        let span = longest.saturating_sub(shortest).as_nanos();
        let drawn = span * u128::from(random) / u128::from(u64::MAX);
        shortest + Duration::from_nanos(u64::try_from(drawn).unwrap_or(u64::MAX))
    }

    pub const fn reset(&mut self) {
        self.failures = 0;
    }
}

/// Signal's request to stay away, which no reset or restart may shorten.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestedDelay {
    until: SystemTime,
    length: Duration,
}

/// Beyond any delay a service would ask for, and still within what a calendar can hold.
const LONGEST_KEPT_DELAY: Duration = Duration::from_hours(24 * 366 * 10);

impl RequestedDelay {
    #[must_use]
    pub fn starting(now: SystemTime, length: Duration) -> Self {
        let length = length.min(LONGEST_KEPT_DELAY);
        let until = now.checked_add(length).unwrap_or(now);
        Self { until, length }
    }

    #[must_use]
    pub const fn saved(until: SystemTime, length: Duration) -> Self {
        Self { until, length }
    }

    #[must_use]
    pub const fn until(self) -> SystemTime {
        self.until
    }

    #[must_use]
    pub const fn length(self) -> Duration {
        self.length
    }

    /// Never more than was asked for, even when the clock has been set back.
    #[must_use]
    pub fn remaining(self, now: SystemTime) -> Duration {
        self.until
            .duration_since(now)
            .unwrap_or_default()
            .min(self.length)
    }
}
