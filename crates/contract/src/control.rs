//! What the administrator's program and the daemon say to each other, one JSON object per line.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// What an answer carries beyond its words. Its form belongs to the command.
pub use serde_json::Value as Details;

/// What the administrator asks for. The daemon checks every value again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    // Empty braces, because serde would let a variant without them carry unknown fields.
    Status {},
    Reload {},
    Link {},
    TrustContact {
        account_id: String,
        alias: String,
    },
    Untrust {
        alias: String,
    },
    Rename {
        alias: String,
        new_alias: String,
    },
    /// Approves a group under a name, or again.
    TrustGroup {
        group_id: String,
        alias: String,
    },
    /// Approves who a message to the group reaches, after it changed.
    ConfirmGroup {
        alias: String,
    },
    /// `alias` is a contact's name, or the account ID of a suspended group member.
    Verify {
        alias: String,
    },
    Pending {},
    /// The safety number of one account that waits, to check who it is. Nothing changes.
    InspectPending {
        account_id: String,
    },
    List {},
    /// What an upgrade asks of the daemon it has started. Kept compatible across versions.
    Readiness {},
    /// Allows a held daemon to start, once the upgrade has removed its marker.
    EnableTraffic {},
}

/// The reply to a request for confirmation. The token names what was shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub token: String,
    pub accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "snake_case")]
pub enum Answer {
    Ok {
        result: Details,
    },
    Refused {
        reason: String,
        next_step: String,
    },
    Confirm {
        token: String,
        details: Details,
    },
    /// Something to show while the command goes on. Nothing is expected in return.
    Show {
        details: Details,
    },
}

impl Answer {
    /// Done, with nothing more to tell.
    #[must_use]
    pub const fn done() -> Self {
        Self::Ok {
            result: Details::Null,
        }
    }
}

/// The line is not the one object that was expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed;

/// # Errors
/// Refuses anything but a single JSON object with each expected field once and no other field.
pub fn parse<Message: DeserializeOwned>(line: &[u8]) -> Result<Message, Malformed> {
    let is_object = line.trim_ascii_start().starts_with(b"{");
    if !is_object {
        return Err(Malformed);
    }
    serde_json::from_slice(line).map_err(|_cause| Malformed)
}

/// # Panics
/// Never for the types of this crate, which always have a JSON form.
#[must_use]
pub fn to_line(message: &impl Serialize) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).expect("messages of this crate are valid JSON");
    line.push(b'\n');
    line
}
