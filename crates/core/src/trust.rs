//! Who may talk: contacts approved by account ID, and what a changed identity means for them.

use std::fmt;

use crate::limits::Collection;
use crate::link::AccountId;
use crate::name::Name;

pub const IDENTITY_BYTES: usize = 33;

/// The public half of an account's identity key, in the form Signal gives it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Identity([u8; IDENTITY_BYTES]);

impl Identity {
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; IDENTITY_BYTES] {
        &self.0
    }
}

/// It identifies a person, so it is not shown by accident.
impl fmt::Debug for Identity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Identity(..)")
    }
}

/// Tells one approval of a contact from the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalId([u8; 16]);

impl ApprovalId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

/// An account that may talk, under the name the administrator gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub approval: ApprovalId,
    pub account: AccountId,
    pub name: Name,
    /// The identity the administrator approved or last verified.
    pub identity: Identity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalRefusal {
    NotPending,
    NameInUse,
    TooManyContacts,
    /// No contact has the name that is to change.
    UnknownName,
}

/// A name belongs to one contact or one group. `groups` are the groups' names.
///
/// # Errors
/// Refuses a sender who has not written, a name that is taken and more contacts than are kept.
pub fn may_approve(
    contacts: &[Contact],
    groups: &[Name],
    is_pending: bool,
    name: &Name,
) -> Result<(), ApprovalRefusal> {
    if !is_pending {
        Err(ApprovalRefusal::NotPending)
    } else if groups.contains(name) || contacts.iter().any(|contact| contact.name == *name) {
        Err(ApprovalRefusal::NameInUse)
    } else if contacts.len() >= Collection::Contacts.limit() {
        Err(ApprovalRefusal::TooManyContacts)
    } else {
        Ok(())
    }
}

/// The contact who has `name`, when they may be called `new_name` instead.
///
/// # Errors
/// Refuses a name no contact has, and a new name that is taken.
pub fn may_rename<'contacts>(
    contacts: &'contacts [Contact],
    groups: &[Name],
    name: &Name,
    new_name: &Name,
) -> Result<&'contacts Contact, ApprovalRefusal> {
    let contact = contacts
        .iter()
        .find(|contact| contact.name == *name)
        .ok_or(ApprovalRefusal::UnknownName)?;
    if groups.contains(new_name) || contacts.iter().any(|contact| contact.name == *new_name) {
        return Err(ApprovalRefusal::NameInUse);
    }
    Ok(contact)
}

/// What may pass between a contact and the apps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Trusted,
    Suspended,
    /// This identity was not approved: suspend before anything else happens.
    Changed(Identity),
}

/// Judges a contact by the identity `presented` with a message, when there is one.
#[must_use]
pub fn standing(contact: &Contact, is_suspended: bool, presented: Option<Identity>) -> Standing {
    if is_suspended {
        return Standing::Suspended;
    }
    presented
        .filter(|identity| *identity != contact.identity)
        .map_or(Standing::Trusted, Standing::Changed)
}
