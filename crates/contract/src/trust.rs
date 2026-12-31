//! What the trust commands show. Account IDs and aliases are for the administrator alone, and no
//! message text is ever part of it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::control::{Details, Malformed};

/// A sender who wrote and is not approved.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingEntry {
    pub account_id: String,
    pub seconds_since_seen: u64,
    pub count: u64,
    /// The sender is the linked account itself: its chat is Signal's Note to Self.
    pub is_this_account: bool,
    /// Shown to the administrator alone, as the last checked message carried it.
    #[serde(default)]
    pub phone_number: Option<String>,
}

/// A number is not shown by accident.
impl fmt::Debug for PendingEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingEntry")
            .field("account_id", &self.account_id)
            .field("seconds_since_seen", &self.seconds_since_seen)
            .field("count", &self.count)
            .field("is_this_account", &self.is_this_account)
            .finish_non_exhaustive()
    }
}

/// A group that someone trusted wrote in and that is not approved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingGroupEntry {
    pub group_id: String,
    pub seconds_since_seen: u64,
    pub count: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingList {
    pub pending: Vec<PendingEntry>,
    #[serde(default)]
    pub groups: Vec<PendingGroupEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactEntry {
    pub alias: String,
    pub account_id: String,
    pub is_suspended: bool,
    /// Signal's Note to Self.
    pub is_this_account: bool,
}

/// An approved group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupEntry {
    pub alias: String,
    pub group_id: String,
    pub member_count: u64,
    /// Nothing is sent to it until `confirm-group`.
    pub is_paused: bool,
    /// The account is no member any more.
    pub has_left: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContactList {
    pub contacts: Vec<ContactEntry>,
    #[serde(default)]
    pub groups: Vec<GroupEntry>,
    /// The account IDs of suspended group members who are no contacts.
    #[serde(default)]
    pub suspended_members: Vec<String>,
}

/// One member of a group, as the administrator is shown them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact shown about a member"
)]
pub struct MemberEntry {
    pub account_id: String,
    /// The name of a member who is a contact.
    pub alias: Option<String>,
    pub is_this_account: bool,
    pub is_administrator: bool,
    pub is_suspended: bool,
    /// Their approval as a contact was taken back.
    pub is_revoked: bool,
}

/// What the administrator is asked to confirm before trusting a group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupCheck {
    pub alias: String,
    pub group_id: String,
    /// Written by the group's members, so it is shown only and grants nothing.
    pub title: String,
    pub members: Vec<MemberEntry>,
}

/// What the administrator is asked to confirm before messages go to a group again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudienceCheck {
    pub alias: String,
    pub group_id: String,
    pub members: Vec<MemberEntry>,
    /// Account IDs that joined, or joined again, since the last approval.
    pub joined: Vec<String>,
    /// Account IDs that left since the last approval.
    pub left: Vec<String>,
    /// The group changed more often than these departures and joins explain.
    pub has_unexplained_revision: bool,
}

/// What the administrator is asked to confirm before trusting an identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafetyCheck {
    pub alias: String,
    pub account_id: String,
    /// `None` for the own account: both ends are one, so there is nothing to compare.
    pub safety_number: Option<String>,
    pub is_suspended: bool,
    pub is_this_account: bool,
}

/// What helps to tell who a waiting account is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingCheck {
    pub account_id: String,
    /// `None` for the own account: both ends are one, so there is nothing to compare.
    pub safety_number: Option<String>,
    pub is_this_account: bool,
    #[serde(default)]
    pub phone_number: Option<String>,
}

impl fmt::Debug for PendingCheck {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingCheck")
            .field("account_id", &self.account_id)
            .field("safety_number", &self.safety_number)
            .field("is_this_account", &self.is_this_account)
            .finish_non_exhaustive()
    }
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
    PendingCheck,
    Verified,
    GroupCheck,
    AudienceCheck,
    GroupEntry
);
