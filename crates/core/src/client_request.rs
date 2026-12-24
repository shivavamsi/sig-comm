//! What an app puts into a request, checked before anything looks at it.

use std::time::SystemTime;

use crate::limits::{CLIENT_ID_WINDOW, MAXIMUM_CLIENT_ID_BYTES, MAXIMUM_SCOPE_ID_BYTES};
use crate::send_request::Asked;
use crate::send_state::SendId;

/// Without spaces, so that it cannot be confused with what stands beside it.
fn is_visible_ascii(text: &str, longest: usize) -> bool {
    !text.is_empty() && text.len() <= longest && text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The name an app gives one send, so that asking again makes no second one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientId(String);

impl ClientId {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        is_visible_ascii(text, MAXIMUM_CLIENT_ID_BYTES).then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Names an app on one link. An app gets it when it introduces itself and returns it with each send.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ScopeId(String);

impl ScopeId {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        is_visible_ascii(text, MAXIMUM_SCOPE_ID_BYTES).then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How a text is to be read before it is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextFormat {
    #[default]
    Plain,
    Markdown,
}

/// What is kept under a client ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kept {
    /// The send has no result yet, and what was asked is still there to compare with.
    Unfinished { send: SendId, asked: Asked },
    /// Only the send's ID is left.
    Ended { send: SendId, at: SystemTime },
}

/// What a request with a client ID is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    New,
    /// Asked before, so nothing more is sent.
    Same(SendId),
    /// The ID stands for something else.
    Conflict,
}

impl Repeat {
    /// `now` is none while the time is in doubt, and then no ID is taken to be old enough to use
    /// again.
    #[must_use]
    pub fn of(kept: Option<&Kept>, asked: &Asked, now: Option<SystemTime>) -> Self {
        match kept {
            None => Self::New,
            Some(Kept::Unfinished { send, asked: first }) if first == asked => Self::Same(*send),
            Some(Kept::Unfinished { .. }) => Self::Conflict,
            // A clock set back makes it look new, which only keeps it longer.
            Some(Kept::Ended { send, at }) => match now.map(|now| now.duration_since(*at)) {
                Some(Ok(age)) if age >= CLIENT_ID_WINDOW => Self::New,
                _ => Self::Same(*send),
            },
        }
    }
}
