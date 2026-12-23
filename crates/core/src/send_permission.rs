//! Whether a send may be accepted, and whether an accepted one may still go out.

use std::time::SystemTime;

use crate::chat_timer::ChatTimer;
use crate::limits::MAXIMUM_PART_BYTES;
use crate::retry::is_expired;
use crate::send_state::{AcceptedSend, FailureReason};
use crate::text_message::TextMessage;
use crate::trust::Contact;

/// Why a send is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendRefusal {
    /// Nothing is being sent at present.
    Unavailable,
    /// The chat is not one that may be written to.
    DeniedChat,
    Suspended,
    TimerUnknown,
    TimerActive,
    TextEmpty,
    TextTooLong,
    Capacity,
}

/// What is known of the chat a send is for.
#[derive(Debug, Clone, Copy)]
pub struct ChatState<'contact> {
    /// The contact whose chat it is. Absent for anyone who is not one.
    pub contact: Option<&'contact Contact>,
    pub is_suspended: bool,
    /// Absent while no message in the chat has shown it.
    pub timer: Option<ChatTimer>,
}

/// # Errors
/// Refuses an empty text and one too long for a part.
pub fn text_to_send(text: &str) -> Result<TextMessage, SendRefusal> {
    if text.len() > MAXIMUM_PART_BYTES {
        return Err(SendRefusal::TextTooLong);
    }
    TextMessage::new(text.to_owned()).ok_or(SendRefusal::TextEmpty)
}

#[must_use]
pub const fn refusal_to_accept(chat: ChatState<'_>) -> Option<SendRefusal> {
    if chat.contact.is_none() {
        return Some(SendRefusal::DeniedChat);
    }
    if chat.is_suspended {
        return Some(SendRefusal::Suspended);
    }
    match chat.timer {
        None => Some(SendRefusal::TimerUnknown),
        Some(timer) if timer.is_active() => Some(SendRefusal::TimerActive),
        Some(_) => None,
    }
}

/// Asked before every attempt, retries included.
#[must_use]
pub fn reason_to_stop(
    send: &AcceptedSend,
    chat: ChatState<'_>,
    now: SystemTime,
) -> Option<FailureReason> {
    let Some(contact) = chat
        .contact
        .filter(|contact| contact.approval == send.approval)
    else {
        return Some(FailureReason::AccessRemoved);
    };
    match refusal_to_accept(ChatState {
        contact: Some(contact),
        ..chat
    }) {
        Some(SendRefusal::Suspended) => Some(FailureReason::IdentityChanged),
        Some(SendRefusal::TimerUnknown) => Some(FailureReason::TimerUnknown),
        Some(SendRefusal::TimerActive) => Some(FailureReason::TimerActive),
        _ => is_expired(send.expires, now).then_some(FailureReason::Expired),
    }
}
