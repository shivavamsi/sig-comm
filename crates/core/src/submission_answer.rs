//! What Signal's answer to a submission means for the part that was submitted. Only an answer that
//! proves Signal took nothing lets the part be tried again.

use std::time::Duration;

use crate::account::DeviceId;
use crate::send_state::{FailureReason, PartState};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmissionAnswer {
    Accepted,
    /// Nothing was taken, because the devices named are not those of the account.
    DevicesChanged {
        missing: Vec<DeviceId>,
        extra: Vec<DeviceId>,
        stale: Vec<DeviceId>,
    },
    /// Nothing was taken, and nothing will be for this long.
    WaitRequested(Duration),
    /// Nothing was taken until the operator does what Signal asks.
    Challenged(Option<Duration>),
    /// There is no such account.
    NoSuchAccount,
    /// It may or may not have been taken.
    InDoubt,
}

impl SubmissionAnswer {
    #[must_use]
    pub const fn part_state(&self) -> PartState {
        match self {
            Self::Accepted => PartState::Accepted,
            Self::DevicesChanged { .. } | Self::WaitRequested(_) | Self::Challenged(_) => {
                PartState::Waiting
            }
            Self::NoSuchAccount => PartState::Refused,
            Self::InDoubt => PartState::Uncertain,
        }
    }

    /// Why the send cannot go on, when this answer says it cannot.
    #[must_use]
    pub const fn failure(&self) -> Option<FailureReason> {
        match self {
            Self::NoSuchAccount => Some(FailureReason::AccountNotFound),
            _ => None,
        }
    }

    /// The devices whose sessions this answer shows to be of no more use.
    #[must_use]
    pub fn outdated_devices(&self) -> Vec<DeviceId> {
        match self {
            Self::DevicesChanged { extra, stale, .. } => {
                extra.iter().chain(stale).copied().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether this answer shows that a device has to be looked up.
    #[must_use]
    pub const fn lacks_devices(&self) -> bool {
        match self {
            Self::DevicesChanged { missing, stale, .. } => {
                !(missing.is_empty() && stale.is_empty())
            }
            _ => false,
        }
    }
}
