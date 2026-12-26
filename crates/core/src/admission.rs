//! What becomes of a message from someone trusted, decided from what it means and from how much
//! its sender has sent.

use std::time::SystemTime;

use crate::chat_timer::ChatTimer;
use crate::link::AccountId;
use crate::sender_rate;
use crate::text_message::TextMessage;

/// Why a message is deliberately dropped. Each is counted, without the sender or the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardReason {
    RateLimited,
    TextTooLarge,
    /// The rest of the text is attached as a file.
    LongText,
    Disappearing,
    Unsupported,
    Unreadable,
    /// Trust in the sender was withdrawn.
    Withdrawn,
    InternalFault,
    /// No app has the chat.
    Unassigned,
    NoListener,
    /// Written in a group the administrator has not approved.
    GroupNotApproved,
    /// The sender or our account is not in the group.
    NotAMember,
    /// Signal could not be asked in time who is in the group.
    MembershipUnconfirmed,
    /// A direct message from someone who is only a member of an approved group.
    NotAContact,
}

impl DiscardReason {
    pub const ALL: [Self; 14] = [
        Self::RateLimited,
        Self::TextTooLarge,
        Self::LongText,
        Self::Disappearing,
        Self::Unsupported,
        Self::Unreadable,
        Self::Withdrawn,
        Self::InternalFault,
        Self::Unassigned,
        Self::NoListener,
        Self::GroupNotApproved,
        Self::NotAMember,
        Self::MembershipUnconfirmed,
        Self::NotAContact,
    ];

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::RateLimited => "rate_limited",
            Self::TextTooLarge => "text_too_large",
            Self::LongText => "long_text",
            Self::Disappearing => "disappearing",
            Self::Unsupported => "unsupported",
            Self::Unreadable => "unreadable",
            Self::Withdrawn => "withdrawn",
            Self::InternalFault => "internal_fault",
            Self::Unassigned => "unassigned",
            Self::NoListener => "no_listener",
            Self::GroupNotApproved => "group_not_approved",
            Self::NotAMember => "not_a_member",
            Self::MembershipUnconfirmed => "membership_unconfirmed",
            Self::NotAContact => "not_a_contact",
        }
    }

    /// The number that marks the reason in stored data, so it never changes.
    #[must_use]
    pub const fn stored_code(self) -> u8 {
        match self {
            Self::RateLimited => 1,
            Self::TextTooLarge => 2,
            Self::LongText => 3,
            Self::Disappearing => 4,
            Self::Unsupported => 5,
            Self::Unreadable => 6,
            Self::Withdrawn => 7,
            Self::InternalFault => 8,
            Self::Unassigned => 9,
            Self::NoListener => 10,
            Self::GroupNotApproved => 11,
            Self::NotAMember => 12,
            Self::MembershipUnconfirmed => 13,
            Self::NotAContact => 14,
        }
    }
}

/// What the content of a message amounts to. `timer` is what it tells about its chat's timer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Meaning {
    /// A standalone text.
    Text {
        text: TextMessage,
        timer: Option<ChatTimer>,
    },
    Discard {
        reason: DiscardReason,
        timer: Option<ChatTimer>,
    },
    /// Nothing for an app, and nothing worth counting.
    Control { timer: Option<ChatTimer> },
    /// The account's own phone wrote to someone.
    SentByUs {
        to: AccountId,
        timer: Option<ChatTimer>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    /// The text is saved, and these are the sender's times from now on.
    Save(TextMessage, Vec<SystemTime>),
    Discard(DiscardReason),
    Nothing,
}

/// `accepted` holds when the sender's recent messages arrived, and `limit` how many a minute may
/// hold.
#[must_use]
pub fn admit(
    meaning: Meaning,
    accepted: &[SystemTime],
    arrival: SystemTime,
    limit: u32,
) -> Admission {
    match meaning {
        Meaning::Text { text, .. } => match sender_rate::accepted(accepted, arrival, limit) {
            Some(times) => Admission::Save(text, times),
            None => Admission::Discard(DiscardReason::RateLimited),
        },
        Meaning::Discard { reason, .. } => Admission::Discard(reason),
        Meaning::Control { .. } | Meaning::SentByUs { .. } => Admission::Nothing,
    }
}
