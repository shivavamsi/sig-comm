//! Whether the daemon still moves. Only time the computer is awake counts.

use std::time::Duration;

/// How often the watchdog looks, and how often each thread is asked to move.
pub const PROGRESS_INTERVAL: Duration = Duration::from_secs(5);
/// How long a thread may stand still before the daemon is ended.
pub const STALL_LIMIT: Duration = Duration::from_secs(60);

/// What the watchdog has seen of the main thread and the state thread.
#[derive(Debug)]
pub struct Watch {
    limit: Duration,
    looked_at: Duration,
    /// Each thread's count, and when it last changed.
    seen: [(u64, Duration); 2],
}

impl Watch {
    #[must_use]
    pub const fn new(now: Duration, limit: Duration) -> Self {
        Self {
            limit,
            looked_at: now,
            seen: [(0, now); 2],
        }
    }

    /// Whether a thread has stood still for the whole limit.
    pub fn is_stalled(&mut self, now: Duration, counts: [u64; 2]) -> bool {
        // A long gap between looks means the whole process was held still, the watchdog with it.
        let was_held = now.saturating_sub(self.looked_at) > self.limit / 2;
        self.looked_at = now;
        let mut is_stalled = false;
        for (seen, count) in self.seen.iter_mut().zip(counts) {
            if was_held || seen.0 != count {
                *seen = (count, now);
            }
            is_stalled |= now.saturating_sub(seen.1) >= self.limit;
        }
        is_stalled
    }
}
