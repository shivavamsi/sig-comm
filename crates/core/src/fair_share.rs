//! Shares a limited queue among apps. Half is split equally and guaranteed. The other half is
//! open to whoever asks first, so one app's flood cannot take another's places.

use crate::limits::{Collection, DATA_RESERVE_BYTES, MAXIMUM_TEXT_BYTES};

/// An amount of places and bytes: what a queue holds, or what one app has in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub places: usize,
    pub bytes: u64,
}

impl Usage {
    const fn plus(self, other: Self) -> Self {
        Self {
            places: self.places.saturating_add(other.places),
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }

    const fn beyond(self, limit: Self) -> Self {
        Self {
            places: self.places.saturating_sub(limit.places),
            bytes: self.bytes.saturating_sub(limit.bytes),
        }
    }
}

/// How many bytes of text may wait for apps: half of the room for new work, and no more than the
/// places could ever hold. The other half is left for sessions, sends and results.
#[must_use]
pub fn incoming_bytes(data_budget: u64) -> u64 {
    let places = u64::try_from(Collection::IncomingMessages.limit()).unwrap_or(u64::MAX);
    let longest = u64::try_from(MAXIMUM_TEXT_BYTES).unwrap_or(u64::MAX);
    (data_budget.saturating_sub(DATA_RESERVE_BYTES) / 2).min(places.saturating_mul(longest))
}

/// What each of `apps` apps can always have of `capacity`.
#[must_use]
pub fn guaranteed(capacity: Usage, apps: usize) -> Usage {
    Usage {
        places: (capacity.places / 2).checked_div(apps).unwrap_or(0),
        bytes: (capacity.bytes / 2)
            .checked_div(u64::try_from(apps).unwrap_or(u64::MAX))
            .unwrap_or(0),
    }
}

/// Whether one more item of `bytes` bytes fits for the app that holds `app`, while `others` holds
/// what each other app has and `unowned` what belongs to none.
#[must_use]
pub fn has_room(
    capacity: Usage,
    apps: usize,
    app: Usage,
    others: &[Usage],
    unowned: Usage,
    bytes: u64,
) -> bool {
    if apps == 0 {
        return false;
    }
    let share = guaranteed(capacity, apps);
    let open = Usage {
        places: capacity
            .places
            .saturating_sub(share.places.saturating_mul(apps)),
        bytes: capacity.bytes.saturating_sub(
            share
                .bytes
                .saturating_mul(u64::try_from(apps).unwrap_or(u64::MAX)),
        ),
    };
    let after = app.plus(Usage { places: 1, bytes });
    let taken = others
        .iter()
        .fold(after.beyond(share).plus(unowned), |taken, other| {
            taken.plus(other.beyond(share))
        });
    taken.places <= open.places && taken.bytes <= open.bytes
}
