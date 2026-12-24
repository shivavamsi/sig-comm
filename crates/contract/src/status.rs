//! What the daemon tells about itself. It names no contact and holds no content.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::control::{Answer, Details, Malformed};
use crate::notification::Connection;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusReport {
    pub ready: bool,
    pub blocked: Vec<Problem>,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub facts: Facts,
}

/// The facts behind the answer, as far as the caller may see them. Nothing where one cannot be
/// read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Facts {
    pub connection: Option<Connection>,
    pub connection_since_ms: Option<u64>,
    pub daemon_version: String,
    pub libsignal_version: String,
    pub libsignal_released_ms: u64,
    pub started_ms: Option<u64>,
    /// `stopped`, `unknown` or `none`.
    pub previous_exit: Option<String>,
    pub restarts_in_last_day: Option<u32>,
    /// For an account that apps run as: what is theirs, one entry for each.
    pub own: Vec<OwnUse>,
    /// For the administrator: everything.
    pub totals: Option<Totals>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnUse {
    pub app: String,
    pub queue: Option<QueueUse>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Totals {
    pub queue: Option<QueueUse>,
    /// By app name.
    pub apps: BTreeMap<String, Option<QueueUse>>,
    pub storage: Option<Storage>,
    pub pending_senders: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueUse {
    pub waiting_events: u64,
    pub waiting_bytes: u64,
    /// Parts of sends that have no result yet.
    pub unfinished_parts: u64,
    pub oldest_age_ms: Option<u64>,
    /// By reason.
    pub discarded: BTreeMap<String, u64>,
    pub recovery_failures: u64,
    pub blocked_chats: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    pub used_bytes: u64,
    pub budget_bytes: u64,
    pub reserve_bytes: u64,
}

impl StatusReport {
    /// # Errors
    /// Refuses a result that is not a status report.
    pub fn from_result(result: Details) -> Result<Self, Malformed> {
        serde_json::from_value(result).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: a report is made of text and flags, which always have a JSON form.
    #[must_use]
    pub fn into_answer(self) -> Answer {
        let result = serde_json::to_value(self).expect("a report is valid JSON");
        Answer::Ok { result }
    }
}

/// What an upgrade asks the daemon it has started. The version that asks is the old one, so what
/// later versions add is passed over, not refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadinessReport {
    pub version: String,
    /// Why the daemon cannot work, by the names apps are warned with.
    pub blocked: Vec<String>,
}

impl ReadinessReport {
    /// # Errors
    /// Refuses a result that is not such a report.
    pub fn from_result(result: Details) -> Result<Self, Malformed> {
        serde_json::from_value(result).map_err(|_cause| Malformed)
    }

    /// # Panics
    /// Never: a report is made of text, which always has a JSON form.
    #[must_use]
    pub fn into_answer(self) -> Answer {
        let result = serde_json::to_value(self).expect("a report is valid JSON");
        Answer::Ok { result }
    }
}

/// One reason the daemon cannot work, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub reason: String,
    pub next_step: String,
}
