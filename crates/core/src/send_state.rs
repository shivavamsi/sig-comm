//! A send, its parts and how far each got, and the one result the send ends with.

use std::fmt;
use std::time::SystemTime;

use crate::chat_id::ChatId;
use crate::formatting::StyleRange;
use crate::link::{AccountId, LinkNumber};
use crate::submission::DeviceMessage;
use crate::text_message::{EventId, TextMessage};
use crate::trust::ApprovalId;

/// A send's identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SendId([u8; SEND_ID_BYTES]);

pub const SEND_ID_BYTES: usize = 16;

impl SendId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; SEND_ID_BYTES]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; SEND_ID_BYTES] {
        &self.0
    }

    /// Where a part of this send is kept, so that the parts sort together and in order.
    #[must_use]
    pub fn part_key(&self, part: u16) -> Vec<u8> {
        [self.0.as_slice(), &part.to_be_bytes()].concat()
    }
}

impl fmt::Display for SendId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "s-{:032x}", u128::from_be_bytes(self.0))
    }
}

/// The message a send quotes, which Signal knows by its author and the time it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quoted {
    pub author: AccountId,
    pub sent_milliseconds: u64,
}

/// A send as it was accepted. Nothing in it changes afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AcceptedSend {
    pub id: SendId,
    /// The ID under which its result is told.
    pub event: EventId,
    pub link: LinkNumber,
    /// The approval of the contact it was accepted for. Another approval does not carry it over.
    pub approval: ApprovalId,
    pub chat: ChatId,
    pub queued: SystemTime,
    pub expires: SystemTime,
    pub total_parts: u16,
}

/// One part of a send. Parts go out in the order of their numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendPart {
    pub send: AcceptedSend,
    pub number: u16,
    /// The time the message carries, which names it to its recipient and never changes.
    pub sent_milliseconds: u64,
    pub state: PartState,
    pub attempts: u32,
    pub next_attempt: SystemTime,
    pub text: TextMessage,
    pub styles: Vec<StyleRange>,
    /// Those a part to a group goes to, and how far it got with each. Empty for a direct chat.
    pub members: Vec<MemberAttempt>,
}

/// One member's turn at one part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberAttempt {
    pub account: AccountId,
    pub state: PartState,
}

/// How many members a send to a group was for, and how many Signal accepted all of it for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemberCounts {
    pub accepted: u16,
    pub total: u16,
}

/// The copy of an accepted part for our other devices, as it is kept until it has been tried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncCopy {
    pub send: SendId,
    pub number: u16,
    /// The time the copied message carries.
    pub sent_milliseconds: u64,
    pub expires: SystemTime,
    /// Already encrypted, one for each device.
    pub messages: Vec<DeviceMessage>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartState {
    Waiting,
    /// Handed to Signal, with no answer recorded yet.
    Attempting,
    Accepted,
    Refused,
    Uncertain,
    Skipped,
}

impl PartState {
    const ALL: [Self; 6] = [
        Self::Waiting,
        Self::Attempting,
        Self::Accepted,
        Self::Refused,
        Self::Uncertain,
        Self::Skipped,
    ];

    /// The number that marks the state in stored data, so it never changes.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Waiting => 0,
            Self::Attempting => 1,
            Self::Accepted => 2,
            Self::Refused => 3,
            Self::Uncertain => 4,
            Self::Skipped => 5,
        }
    }

    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.code() == code)
    }

    /// Whether a part in this state may move on to `next`.
    #[must_use]
    pub const fn can_become(self, next: Self) -> bool {
        matches!(
            (self, next),
            (
                Self::Waiting,
                Self::Attempting | Self::Refused | Self::Skipped
            ) | (
                Self::Attempting,
                Self::Waiting | Self::Accepted | Self::Refused | Self::Uncertain
            )
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendOutcome {
    /// Signal accepted every part.
    Sent,
    /// It cannot be completed, and nothing about it is in doubt.
    Failed,
    /// Some part may or may not have reached Signal.
    Unknown,
}

impl SendOutcome {
    const fn code(self) -> u8 {
        match self {
            Self::Sent => 0,
            Self::Failed => 1,
            Self::Unknown => 2,
        }
    }
}

/// Why a send did not end as sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureReason {
    Expired,
    /// The contact was removed, or approved anew.
    AccessRemoved,
    /// The contact's identity changed, which suspends them.
    IdentityChanged,
    TimerActive,
    TimerUnknown,
    AccountNotFound,
    /// The daemon was linked again.
    Relinked,
    /// Some part may or may not have reached Signal.
    Uncertain,
    /// Someone joined the group, or it changed in a way that may hide that.
    AudienceChanged,
    /// Signal took the message for some members of the group and not for others.
    PartlyAccepted,
}

impl FailureReason {
    const ALL: [Self; 10] = [
        Self::Expired,
        Self::AccessRemoved,
        Self::IdentityChanged,
        Self::TimerActive,
        Self::TimerUnknown,
        Self::AccountNotFound,
        Self::Relinked,
        Self::Uncertain,
        Self::AudienceChanged,
        Self::PartlyAccepted,
    ];

    /// What apps are told.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Expired => "expired",
            Self::AccessRemoved => "access_removed",
            Self::IdentityChanged => "identity_changed",
            Self::TimerActive => "timer_active",
            Self::TimerUnknown => "timer_unknown",
            Self::AccountNotFound => "account_not_found",
            Self::Relinked => "relinked",
            Self::Uncertain => "uncertain",
            Self::AudienceChanged => "audience_changed",
            Self::PartlyAccepted => "partly_accepted",
        }
    }

    /// Never changes, and 0 stands for no reason.
    const fn code(self) -> u8 {
        match self {
            Self::Expired => 1,
            Self::AccessRemoved => 2,
            Self::IdentityChanged => 3,
            Self::TimerActive => 4,
            Self::TimerUnknown => 5,
            Self::AccountNotFound => 6,
            Self::Relinked => 7,
            Self::Uncertain => 8,
            Self::AudienceChanged => 9,
            Self::PartlyAccepted => 10,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendResult {
    pub outcome: SendOutcome,
    /// Absent when everything was sent.
    pub reason: Option<FailureReason>,
    pub confirmed_parts: u16,
    pub total_parts: u16,
    /// Only for a send to a group.
    pub members: Option<MemberCounts>,
}

impl SendResult {
    /// The result of a send that will not continue, which `reason` is why unless it is in doubt.
    /// A part without an answer is never taken as refused.
    #[must_use]
    pub fn ending(parts: &[PartState], reason: FailureReason) -> Self {
        let confirmed = parts
            .iter()
            .filter(|&&part| part == PartState::Accepted)
            .count();
        let is_in_doubt = parts
            .iter()
            .any(|part| matches!(part, PartState::Attempting | PartState::Uncertain));
        let (outcome, reason) = if is_in_doubt {
            (SendOutcome::Unknown, Some(FailureReason::Uncertain))
        } else if confirmed == parts.len() && !parts.is_empty() {
            (SendOutcome::Sent, None)
        } else {
            (SendOutcome::Failed, Some(reason))
        };
        Self {
            outcome,
            reason,
            confirmed_parts: u16::try_from(confirmed).unwrap_or(u16::MAX),
            total_parts: u16::try_from(parts.len()).unwrap_or(u16::MAX),
            members: None,
        }
    }

    #[must_use]
    pub fn to_bytes(self) -> Vec<u8> {
        let mut bytes = vec![
            self.outcome.code(),
            self.reason.map_or(0, FailureReason::code),
        ];
        bytes.extend(self.confirmed_parts.to_be_bytes());
        bytes.extend(self.total_parts.to_be_bytes());
        if let Some(members) = self.members {
            bytes.extend(members.accepted.to_be_bytes());
            bytes.extend(members.total.to_be_bytes());
        }
        bytes
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (
            &[
                outcome,
                reason,
                confirmed_high,
                confirmed_low,
                total_high,
                total_low,
            ],
            rest,
        ) = bytes.split_first_chunk()?;
        let members = match *rest {
            [] => None,
            [accepted_high, accepted_low, members_high, members_low] => Some(MemberCounts {
                accepted: u16::from_be_bytes([accepted_high, accepted_low]),
                total: u16::from_be_bytes([members_high, members_low]),
            }),
            _ => return None,
        };
        let outcome = [SendOutcome::Sent, SendOutcome::Failed, SendOutcome::Unknown]
            .into_iter()
            .find(|known| known.code() == outcome)?;
        let reason = match reason {
            0 => None,
            code => Some(
                FailureReason::ALL
                    .into_iter()
                    .find(|known| known.code() == code)?,
            ),
        };
        Some(Self {
            outcome,
            reason,
            confirmed_parts: u16::from_be_bytes([confirmed_high, confirmed_low]),
            total_parts: u16::from_be_bytes([total_high, total_low]),
            members,
        })
    }
}
