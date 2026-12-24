//! At most so many part attempts in any stretch of the window, retries among them.

use std::time::{Duration, SystemTime};

use crate::limits::{SEND_ATTEMPTS_PER_WINDOW, SEND_RATE_WINDOW};

/// The smallest step the stored times have.
const STEP: Duration = Duration::from_millis(1);

/// The attempts that still count at `now`. One dated later, as a clock set back leaves it, counts
/// as made now, so that it ages like any other.
#[must_use]
pub fn counted(attempts: &[SystemTime], now: SystemTime) -> Vec<SystemTime> {
    attempts
        .iter()
        .map(|&at| at.min(now))
        .filter(|&at| {
            now.duration_since(at)
                .is_ok_and(|age| age <= SEND_RATE_WINDOW)
        })
        .collect()
}

/// How long until one more attempt may be made, given those that are counted.
#[must_use]
pub fn wait_for_room(counted: &[SystemTime], now: SystemTime) -> Option<Duration> {
    let mut oldest_first = counted.to_vec();
    oldest_first.sort_unstable();
    // The one that has to age out before there is room.
    let in_the_way = oldest_first
        .len()
        .checked_sub(SEND_ATTEMPTS_PER_WINDOW)
        .and_then(|index| oldest_first.get(index))?;
    let age = now.duration_since(*in_the_way).unwrap_or_default();
    Some(SEND_RATE_WINDOW.saturating_add(STEP).saturating_sub(age))
}
