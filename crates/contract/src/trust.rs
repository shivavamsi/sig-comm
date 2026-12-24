//! What the trust commands show. Account IDs and aliases are for the administrator alone, and no
//! message text is ever part of it.

use serde::{Deserialize, Serialize};

use crate::control::{Details, Malformed};

/// A sender who wrote and is not approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingEntry {
    pub account_id: String,
    pub seconds_since_seen: u64,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingList {
    pub pending: Vec<PendingEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactEntry {
    pub alias: String,
    pub account_id: String,
    pub is_suspended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactList {
    pub contacts: Vec<ContactEntry>,
}

/// What the administrator is asked to confirm before trusting an identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyCheck {
    pub alias: String,
    pub account_id: String,
    pub safety_number: String,
    pub is_suspended: bool,
}

/// How `verify` ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verified {
    pub alias: String,
    pub safety_number: String,
    /// A suspension was ended.
    pub has_resumed: bool,
}

macro_rules! carried_as_details {
    ($($message:ty),+) => {$(
        impl $message {
            /// # Errors
            /// Refuses details of another form.
            pub fn from_value(details: Details) -> Result<Self, Malformed> {
                serde_json::from_value(details).map_err(|_cause| Malformed)
            }

            /// # Panics
            /// Never: the values are text and numbers, which always have a JSON form.
            #[must_use]
            pub fn into_value(self) -> Details {
                serde_json::to_value(self).expect("trust messages are valid JSON")
            }
        }
    )+};
}

pub(crate) use carried_as_details;

carried_as_details!(
    PendingList,
    ContactList,
    ContactEntry,
    SafetyCheck,
    Verified
);
