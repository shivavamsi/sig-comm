//! A text that has been checked, and the event it becomes for an app.

use std::fmt;
use std::time::SystemTime;

use crate::assignment::AssignmentId;
use crate::chat_id::ChatId;
use crate::delivery_identity::ServerId;
use crate::limits::MAXIMUM_TEXT_BYTES;
use crate::link::AccountId;
use crate::trust::ApprovalId;

#[derive(Clone, PartialEq, Eq)]
pub struct TextMessage(String);

impl TextMessage {
    /// Refuses an empty text and one over the limit.
    #[must_use]
    pub fn new(text: String) -> Option<Self> {
        (!text.is_empty() && text.len() <= MAXIMUM_TEXT_BYTES).then_some(Self(text))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What it says is never shown.
impl fmt::Debug for TextMessage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TextMessage")
            .field("bytes", &self.0.len())
            .finish_non_exhaustive()
    }
}

/// The ID under which an app knows an event. It never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventId([u8; 16]);

impl EventId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Reads the written form, and no other that would mean the same.
    #[must_use]
    pub fn as_written(text: &str) -> Option<Self> {
        let digits = text.strip_prefix("e-")?;
        let id = Self(u128::from_str_radix(digits, 16).ok()?.to_be_bytes());
        (id.to_string() == text).then_some(id)
    }
}

impl fmt::Display for EventId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "e-{:032x}", u128::from_be_bytes(self.0))
    }
}

/// A saved message that waits for its app. In a direct chat the sender names the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingEvent {
    pub id: EventId,
    pub server_id: ServerId,
    pub sender: AccountId,
    /// The sender's own chat for a direct message, and the group's for a group message.
    pub chat: ChatId,
    /// The approval under which it was accepted.
    pub approval: ApprovalId,
    /// The route to the one app that may have it. None only for a text saved before apps existed.
    pub assignment: Option<AssignmentId>,
    /// When the sender says it was sent, which nothing proves.
    pub sent_at: Option<SystemTime>,
    pub received_at: SystemTime,
    pub text: TextMessage,
}
