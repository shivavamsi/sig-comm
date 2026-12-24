//! What a reload would discard for good, which the administrator has to accept.

use serde::{Deserialize, Serialize};

use crate::control::{Details, Malformed};
use crate::trust::carried_as_details;

/// An app that the settings no longer have as it was, and what still waits for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedApp {
    pub app: String,
    /// Messages and send results that it has not taken over.
    pub waiting_events: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Removal {
    pub apps: Vec<RemovedApp>,
}

carried_as_details!(Removal);

/// What a change of trust or of assignments took back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Withdrawal {
    /// Messages that no app had taken over.
    pub discarded_messages: u64,
    pub stopped_sends: u64,
    /// Those of the stopped sends that Signal may have taken.
    pub uncertain_sends: Vec<String>,
}

carried_as_details!(Withdrawal);

/// What a reload asks while sending is held for a verification Signal wants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OneAttempt {
    pub one_attempt: bool,
    /// What the reload took back before asking.
    #[serde(default)]
    pub withdrawn: Withdrawal,
}

carried_as_details!(OneAttempt);
