//! Strangers who wrote and groups that wait to be approved: only which, when and how often, and
//! never more than are kept.

use std::collections::VecDeque;
use std::time::{Duration, SystemTime};

use crate::group::{GroupId, GroupKey};
use crate::limits::Collection;
use crate::link::AccountId;
use crate::phone_number::PhoneNumber;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSender {
    pub account: AccountId,
    pub last_seen: SystemTime,
    pub count: u64,
    /// Higher is more recently seen, whatever the clock says.
    pub recency: u64,
    /// As the last checked message carried it. It decides nothing.
    pub phone_number: Option<PhoneNumber>,
}

/// A group that a contact or the account's own phone wrote in, and that is not approved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingGroup {
    pub group: GroupId,
    /// Came with the message, and is what the group is read with once it is approved.
    pub key: GroupKey,
    pub last_seen: SystemTime,
    pub count: u64,
    pub recency: u64,
}

/// One entry of the list, of either kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waiting {
    Sender(AccountId),
    Group(GroupId),
}

/// What one more message changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Noted {
    pub last_seen: SystemTime,
    pub count: u64,
    pub recency: u64,
    /// The one who makes room for a new entry.
    pub evicted: Option<Waiting>,
}

/// Both kinds share one limit, and the least recently seen of either makes room.
#[must_use]
pub fn noted(
    senders: &[PendingSender],
    groups: &[PendingGroup],
    who: Waiting,
    now: SystemTime,
) -> Noted {
    let entries = || {
        let senders = senders
            .iter()
            .map(|entry| (Waiting::Sender(entry.account), entry.count, entry.recency));
        let groups = groups
            .iter()
            .map(|entry| (Waiting::Group(entry.group), entry.count, entry.recency));
        senders.chain(groups)
    };
    let previous = entries().find(|&(known, ..)| known == who);
    let latest = entries().map(|(.., recency)| recency).max().unwrap_or(0);
    let is_full = entries().count() >= Collection::PendingSenders.limit();
    let evicted = (previous.is_none() && is_full)
        .then(|| entries().min_by_key(|&(.., recency)| recency))
        .flatten()
        .map(|(oldest, ..)| oldest);
    Noted {
        last_seen: now,
        count: previous.map_or(1, |(_, count, _)| count.saturating_add(1)),
        recency: latest.saturating_add(1),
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
