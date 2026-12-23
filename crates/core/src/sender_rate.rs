//! How many messages one sender may have taken in any stretch of a minute, by when they arrived.

use std::time::SystemTime;

use crate::limits::SENDER_RATE_WINDOW;

/// The times to keep once a message that arrived at `arrival` is taken, or `None` when the sender
/// has had `limit` messages taken within a minute of it.
#[must_use]
pub fn accepted(times: &[SystemTime], arrival: SystemTime, limit: u32) -> Option<Vec<SystemTime>> {
    let within_a_minute = |time: &&SystemTime| {
        let apart = arrival
            .duration_since(**time)
            .unwrap_or_else(|later| later.duration());
        apart < SENDER_RATE_WINDOW
    };
    let near = times.iter().filter(within_a_minute).count();
    if near >= usize::try_from(limit).unwrap_or(usize::MAX) {
        return None;
    }
    // Later ones are kept: a message that waited for room is judged after them.
    let still_count = |time: &SystemTime| {
        arrival
            .duration_since(*time)
            .map_or(true, |age| age < SENDER_RATE_WINDOW)
    };
    let mut kept: Vec<SystemTime> = times.iter().copied().filter(still_count).collect();
    kept.push(arrival);
    Some(kept)
}
