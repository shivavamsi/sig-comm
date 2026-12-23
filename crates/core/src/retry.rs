//! When a part that Signal did not take is tried again.

use std::time::{Duration, SystemTime};

const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_mins(5);

/// The wait after `attempts_made` attempts, doubling from one second up to five minutes.
#[must_use]
pub fn wait_after(attempts_made: u32) -> Duration {
    let doublings = attempts_made.saturating_sub(1);
    let wait = 1_u32
        .checked_shl(doublings)
        .map_or(LONGEST_WAIT, |times| FIRST_WAIT.saturating_mul(times));
    wait.min(LONGEST_WAIT)
}

/// The earliest time for the next attempt, which is never sooner than Signal asked for.
#[must_use]
pub fn next_attempt(now: SystemTime, attempts_made: u32, asked: Option<Duration>) -> SystemTime {
    let own = wait_after(attempts_made);
    let wait = asked.map_or(own, |asked| asked.max(own));
    now.checked_add(wait).unwrap_or(now)
}

#[must_use]
pub fn is_expired(expires: SystemTime, now: SystemTime) -> bool {
    now >= expires
}
