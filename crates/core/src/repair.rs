//! Who may be asked to send again, and how often. A sender must not be able to make the daemon
//! work or write without end.

use std::time::{Duration, SystemTime};

use crate::account::DeviceId;
use crate::protocol_error::ProtocolFailure;

pub const REPAIRS_PER_DEVICE_EACH_HOUR: usize = 1;
pub const REPAIRS_PER_CONTACT_EACH_DAY: usize = 5;
const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);

/// What to do about a message that could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// Forget it.
    Discard,
    /// Ask the sender to send it again, and start a new session.
    Repair,
    /// Trust the sender no longer, until the new identity is verified.
    Suspend,
}

/// The repairs made for one contact within the last day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RepairHistory {
    made: Vec<(DeviceId, SystemTime)>,
}

/// A time after `now`, which a clock set back gives, counts as just passed.
fn is_within(at: SystemTime, window: Duration, now: SystemTime) -> bool {
    now.duration_since(at).map_or(true, |age| age < window)
}

impl RepairHistory {
    #[must_use]
    pub const fn of(made: Vec<(DeviceId, SystemTime)>) -> Self {
        Self { made }
    }

    #[must_use]
    pub fn made(&self) -> &[(DeviceId, SystemTime)] {
        &self.made
    }

    /// Notes a repair for `device` and allows it, unless its share or the contact's is used up.
    pub fn allow(&mut self, device: DeviceId, now: SystemTime) -> bool {
        self.made.retain(|&(_, at)| is_within(at, DAY, now));
        let of_this_device = self
            .made
            .iter()
            .filter(|&&(other, at)| other == device && is_within(at, HOUR, now))
            .count();
        let is_allowed = self.made.len() < REPAIRS_PER_CONTACT_EACH_DAY
            && of_this_device < REPAIRS_PER_DEVICE_EACH_HOUR;
        if is_allowed {
            self.made.push((device, now));
        }
        is_allowed
    }
}

/// `is_trusted` is true only for an approved contact, or a confirmed member of an approved group,
/// who is not suspended.
pub fn remedy(
    failure: ProtocolFailure,
    is_trusted: bool,
    history: &mut RepairHistory,
    device: DeviceId,
    now: SystemTime,
) -> Remedy {
    match failure {
        ProtocolFailure::ChangedIdentity => Remedy::Suspend,
        ProtocolFailure::Repairable if is_trusted && history.allow(device, now) => Remedy::Repair,
        ProtocolFailure::Duplicate | ProtocolFailure::Repairable | ProtocolFailure::Malformed => {
            Remedy::Discard
        }
    }
}
