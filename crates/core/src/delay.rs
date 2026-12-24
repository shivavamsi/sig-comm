//! Whether a message is marked delayed. It is judged anew each time it is written to an app, and a
//! message that is not marked may still be old: the sender's time is only what its device says.

use std::time::{Duration, SystemTime};

/// The age beyond which a message is delayed.
pub const DELAY_LIMIT: Duration = Duration::from_mins(5);

/// `now` is absent while the clock cannot be trusted.
#[must_use]
pub fn is_delayed(
    sent_at: Option<SystemTime>,
    received_at: SystemTime,
    now: Option<SystemTime>,
) -> bool {
    let (Some(sent_at), Some(now)) = (sent_at, now) else {
        return true;
    };
    // A time in the future is as little to be trusted as an old one.
    [sent_at, received_at].into_iter().any(|then| {
        now.duration_since(then)
            .map_or(true, |age| age > DELAY_LIMIT)
    })
}
