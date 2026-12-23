//! Strangers who wrote: only who, when and how often, and never more than are kept.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use crate::limits::Collection;
use crate::link::AccountId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingSender {
    pub account: AccountId,
    pub last_seen: SystemTime,
    pub count: u64,
    /// Higher is more recently seen, whatever the clock says.
    pub recency: u64,
}

/// What one more message from a stranger changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noted {
    pub entry: PendingSender,
    /// The one who makes room for a new entry.
    pub evicted: Option<AccountId>,
}

#[must_use]
pub fn noted(entries: &[PendingSender], account: AccountId, now: SystemTime) -> Noted {
    let previous = entries.iter().find(|entry| entry.account == account);
    let latest = entries.iter().map(|entry| entry.recency).max().unwrap_or(0);
    let is_full = entries.len() >= Collection::PendingSenders.limit();
    let evicted = (previous.is_none() && is_full)
        .then(|| entries.iter().min_by_key(|entry| entry.recency))
        .flatten()
        .map(|entry| entry.account);
    Noted {
        entry: PendingSender {
            account,
            last_seen: now,
            count: previous.map_or(1, |entry| entry.count.saturating_add(1)),
            recency: latest.saturating_add(1),
        },
        evicted,
    }
}

/// Allows at most so many in any stretch of the window, measured on a clock that only advances.
#[derive(Debug)]
pub struct RollingAllowance {
    most: usize,
    window: Duration,
    taken: VecDeque<Duration>,
}

impl RollingAllowance {
    #[must_use]
    pub const fn new(most: usize, window: Duration) -> Self {
        Self {
            most,
            window,
            taken: VecDeque::new(),
        }
    }

    pub fn take(&mut self, now: Duration) -> bool {
        while self
            .taken
            .front()
            .is_some_and(|&earliest| now.saturating_sub(earliest) >= self.window)
        {
            self.taken.pop_front();
        }
        let is_allowed = self.taken.len() < self.most;
        if is_allowed {
            self.taken.push_back(now);
        }
        is_allowed
    }
}
