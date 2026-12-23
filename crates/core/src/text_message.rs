//! A text that has been checked, and the event it becomes for an app.

use std::fmt;
use std::time::SystemTime;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

/// A saved message that waits for its app. In a direct chat the sender names the chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingEvent {
    pub id: EventId,
    pub server_id: ServerId,
    pub sender: AccountId,
    /// The approval under which it was accepted.
    pub approval: ApprovalId,
    /// When the sender says it was sent, which nothing proves.
    pub sent_at: Option<SystemTime>,
    pub received_at: SystemTime,
    pub text: TextMessage,
}
