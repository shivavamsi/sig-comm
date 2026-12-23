//! The keys others need to start a conversation with us: when to make more and when to forget old
//! ones. The numbers are Signal Desktop's.

use std::fmt;
use std::time::{Duration, SystemTime};

use crate::account::DeviceId;
use crate::trust::Identity;

pub const FEWEST_ONE_TIME_KEYS: u32 = 10;
pub const ONE_TIME_KEYS_PER_UPLOAD: u32 = 100;
pub const SIGNED_KEY_RENEWAL_AGE: Duration = Duration::from_hours(36);
pub const OLD_KEY_AGE: Duration = Duration::from_hours(90 * 24);
pub const UPKEEP_CHECK_INTERVAL: Duration = Duration::from_hours(6);
pub const UPKEEP_OVERDUE_AGE: Duration = Duration::from_hours(14 * 24);
/// Signal numbers keys from 1 to this.
pub const LARGEST_KEY_NUMBER: u32 = 0x00FF_FFFF;

/// How many keys of one kind stay, which a message on its way may still name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    /// The newest this many stay however old they are.
    pub kept: usize,
    /// Never more than this many stay, however new they are.
    pub most: usize,
}

/// Only a new key every day and a half adds to these.
pub const SIGNED_KEY_RETENTION: Retention = Retention {
    kept: 5,
    most: usize::MAX,
};
/// Whoever takes our keys and sends nothing makes us add more, and they share a limited room with
/// the sessions.
pub const ONE_TIME_KEY_RETENTION: Retention = Retention {
    kept: 200,
    most: 500,
};

/// How many one-time keys of each kind Signal still holds for us.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyCounts {
    pub one_time: u32,
    pub one_time_post_quantum: u32,
}

/// What the keys of one identity need.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Needs {
    pub one_time: bool,
    pub one_time_post_quantum: bool,
    pub signed: bool,
}

impl Needs {
    #[must_use]
    pub fn of(counts: KeyCounts, signed_made: SystemTime, now: SystemTime) -> Self {
        Self {
            one_time: counts.one_time < FEWEST_ONE_TIME_KEYS,
            one_time_post_quantum: counts.one_time_post_quantum < FEWEST_ONE_TIME_KEYS,
            signed: is_older(signed_made, SIGNED_KEY_RENEWAL_AGE, now),
        }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        !(self.one_time || self.one_time_post_quantum || self.signed)
    }
}

/// False for a time after `now`.
fn is_older(than: SystemTime, age: Duration, now: SystemTime) -> bool {
    now.duration_since(than).is_ok_and(|passed| passed >= age)
}

#[must_use]
pub fn is_overdue(last_done: SystemTime, now: SystemTime) -> bool {
    is_older(last_done, UPKEEP_OVERDUE_AGE, now)
}

/// The keys to forget, each given with the time it was made.
#[must_use]
pub fn removable(keys: &[(u32, SystemTime)], retention: Retention, now: SystemTime) -> Vec<u32> {
    let mut newest_first = keys.to_vec();
    newest_first.sort_by_key(|&(_, made)| std::cmp::Reverse(made));
    let mut forgotten: Vec<u32> = newest_first
        .into_iter()
        .enumerate()
        .skip(retention.kept)
        .filter(|&(place, (_, made))| place >= retention.most || is_older(made, OLD_KEY_AGE, now))
        .map(|(_, (number, _))| number)
        .collect();
    forgotten.sort_unstable();
    forgotten
}

#[must_use]
pub const fn next_key_number(last: u32) -> u32 {
    if last >= LARGEST_KEY_NUMBER {
        1
    } else {
        last + 1
    }
}

/// The public half of a one-time key.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicPreKey {
    pub number: u32,
    pub public_key: Vec<u8>,
}

/// The key's bytes say nothing to a reader.
impl fmt::Debug for PublicPreKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PublicPreKey")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

/// The public half of a key with its signature by our identity.
#[derive(Clone, PartialEq, Eq)]
pub struct SignedPublicKey {
    pub number: u32,
    pub public_key: Vec<u8>,
    pub signature: Vec<u8>,
}

/// The key's bytes say nothing to a reader.
impl fmt::Debug for SignedPublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SignedPublicKey")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

/// What Signal hands out so that a session with one device can be started.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceBundle {
    pub device: DeviceId,
    pub registration_id: u32,
    pub identity: Identity,
    pub signed: SignedPublicKey,
    /// Absent once Signal has none left.
    pub one_time: Option<PublicPreKey>,
    pub post_quantum: SignedPublicKey,
}

impl fmt::Debug for DeviceBundle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeviceBundle")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

/// What one upload gives Signal. A kind left empty stays as Signal has it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct KeyUpload {
    pub one_time: Vec<PublicPreKey>,
    pub one_time_post_quantum: Vec<SignedPublicKey>,
    pub signed: Option<SignedPublicKey>,
    pub last_resort: Option<SignedPublicKey>,
}

impl fmt::Debug for KeyUpload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("KeyUpload(..)")
    }
}

/// The numbers of saved keys that Signal is not yet known to have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyNumbers {
    pub one_time: Vec<u32>,
    pub one_time_post_quantum: Vec<u32>,
    pub signed: Option<u32>,
    pub last_resort: Option<u32>,
}

/// How far the upkeep of one identity's keys has come.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpkeepProgress {
    /// When the keys were last found or made sufficient.
    pub last_done: SystemTime,
    pub signed_made: SystemTime,
    pub pending: Option<KeyNumbers>,
    /// The number given last to a key of each family. Zero before the first.
    pub last_one_time: u32,
    pub last_post_quantum: u32,
    pub last_signed: u32,
}

impl UpkeepProgress {
    /// Where a link starts: its signed keys were made with it.
    #[must_use]
    pub const fn linked_at(time: SystemTime) -> Self {
        Self {
            last_done: time,
            signed_made: time,
            pending: None,
            last_one_time: 0,
            last_post_quantum: 0,
            last_signed: 0,
        }
    }
}
