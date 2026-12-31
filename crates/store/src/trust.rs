//! Contacts, senders waiting for approval and suspensions. Contacts and waiting senders belong to
//! one link. A suspension belongs to the two accounts, and outlives both links and approvals.

use std::time::{Duration, SystemTime};

use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::pending::{PendingSender, Waiting, noted};
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::send_state::FailureReason;
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_core::withdrawal::Withdrawn;

use crate::account::milliseconds_since_1970;
use crate::groups::{groups_waiting, revoke};
use crate::incoming::forget_chat;
use crate::protocol::{LinkChange, forget_sessions};
use crate::transaction::KeyAndValue;
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
/// A waiting sender's number is kept from this version on.
const NUMBERED_VERSION: u8 = 2;

fn contact_record(contact: &Contact) -> Vec<u8> {
    [
        &[RECORD_VERSION],
        contact.approval.bytes().as_slice(),
        contact.identity.bytes(),
        contact.name.as_str().as_bytes(),
    ]
    .concat()
}

pub(crate) fn contact_from(account: AccountId, value: &[u8]) -> Option<Contact> {
    let (&[version], rest) = value.split_first_chunk()?;
    let (approval, rest) = rest.split_first_chunk()?;
    let (identity, name) = rest.split_first_chunk::<33>()?;
    (version == RECORD_VERSION).then_some(())?;
    Some(Contact {
        approval: ApprovalId::from_bytes(*approval),
        account,
        name: Name::parse(std::str::from_utf8(name).ok()?)?,
        identity: Identity::from_bytes(identity)?,
    })
}

fn pending_record(entry: &PendingSender) -> Vec<u8> {
    let number = entry.phone_number.as_ref().map_or("", PhoneNumber::as_str);
    [
        &[NUMBERED_VERSION],
        entry.recency.to_be_bytes().as_slice(),
        &milliseconds_since_1970(entry.last_seen).to_be_bytes(),
        &entry.count.to_be_bytes(),
        // A number has at most 16 bytes.
        &[u8::try_from(number.len()).unwrap_or_default()],
        number.as_bytes(),
    ]
    .concat()
}

fn pending_from(account: AccountId, value: &[u8]) -> Option<PendingSender> {
    let (&[version], rest) = value.split_first_chunk()?;
    let (recency, rest) = rest.split_first_chunk()?;
    let (last_seen, rest) = rest.split_first_chunk()?;
    let (count, rest) = rest.split_first_chunk()?;
    let phone_number = match (version, rest) {
        (RECORD_VERSION, []) | (NUMBERED_VERSION, [0]) => None,
        (NUMBERED_VERSION, [length, number @ ..]) if usize::from(*length) == number.len() => {
            Some(PhoneNumber::parse(std::str::from_utf8(number).ok()?)?)
        }
        _ => return None,
    };
    let since = Duration::from_millis(u64::from_be_bytes(*last_seen));
    Some(PendingSender {
        account,
        last_seen: SystemTime::UNIX_EPOCH.checked_add(since)?,
        count: u64::from_be_bytes(*count),
        recency: u64::from_be_bytes(*recency),
        phone_number,
    })
}

pub(crate) fn senders_waiting(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<PendingSender>, StoreError> {
    let prefix = link.key(&[]);
    transaction
        .records_with_prefix(Collection::PendingSenders, &prefix)?
        .iter()
        // Waiting groups share the collection, under keys that end with a group ID.
        .filter_map(|(key, value)| {
            let account = key.get(prefix.len()..)?.try_into().ok()?;
            Some((AccountId::from_bytes(account), value))
        })
        .map(|(account, value)| pending_from(account, value).ok_or(StoreError::Unavailable))
        .collect()
}

/// Counts one more message from a sender who is not approved.
fn note_sender(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    account: AccountId,
    phone_number: Option<PhoneNumber>,
    seen: SystemTime,
) -> Result<(), StoreError> {
    let senders = senders_waiting(transaction, link)?;
    let groups = groups_waiting(transaction, link)?;
    let change = noted(&senders, &groups, Waiting::Sender(account), seen);
    let entry = PendingSender {
        account,
        last_seen: change.last_seen,
        count: change.count,
        recency: change.recency,
        phone_number,
    };
    if let Some(evicted) = change.evicted {
        transaction.delete_record(Collection::PendingSenders, &waiting_key(link, evicted))?;
    }
    let key = link.key(account.bytes());
    transaction.put_record(Collection::PendingSenders, &key, &pending_record(&entry))
}

impl LinkChange<'_, '_> {
    /// [`Store::note_pending`] as one part of the change a message makes.
    ///
    /// # Errors
    /// Fails when the waiting list cannot be read or written.
    pub fn note_pending(&mut self, account: AccountId, seen: SystemTime) -> Result<(), StoreError> {
        // Only our own account is noted here, and it has no number.
        let outcome = note_sender(self.transaction, self.link, account, None, seen);
        self.noted(outcome)
    }
}

/// Where one entry of the waiting list is kept.
pub(crate) fn waiting_key(link: LinkNumber, who: Waiting) -> Vec<u8> {
    match who {
        Waiting::Sender(account) => link.key(account.bytes()),
        Waiting::Group(group) => link.key(group.bytes()),
    }
}

/// Every record of one link in a collection whose keys end with the account.
fn of_link<Entry>(
    transaction: &Transaction<'_>,
    collection: Collection,
    link: LinkNumber,
    read: impl Fn(AccountId, &[u8]) -> Option<Entry>,
) -> Result<Vec<Entry>, StoreError> {
    let prefix = link.key(&[]);
    transaction
        .records_with_prefix(collection, &prefix)?
        .iter()
        .map(|(key, value): &KeyAndValue| {
            let account = key.get(prefix.len()..)?.try_into().ok()?;
            read(AccountId::from_bytes(account), value)
        })
        .collect::<Option<_>>()
        .ok_or(StoreError::Unavailable)
}

impl Store {
    /// # Errors
    /// Fails when the data cannot be read or is not a list of contacts.
    pub fn contacts(&self, link: LinkNumber) -> Result<Vec<Contact>, StoreError> {
        self.read(|transaction| of_link(transaction, Collection::Contacts, link, contact_from))
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a contact.
    pub fn contact(
        &self,
        link: LinkNumber,
        account: AccountId,
    ) -> Result<Option<Contact>, StoreError> {
        let key = link.key(account.bytes());
        self.read(|transaction| transaction.record(Collection::Contacts, &key))?
            .map(|value| contact_from(account, &value).ok_or(StoreError::Unavailable))
            .transpose()
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a list of senders.
    pub fn pending_senders(&self, link: LinkNumber) -> Result<Vec<PendingSender>, StoreError> {
        self.read(|transaction| senders_waiting(transaction, link))
    }

    /// Counts one more message from a sender who is not approved, and keeps the number it came
    /// with in place of any earlier one.
    ///
    /// # Errors
    /// Stores nothing when there is no room for it.
    pub fn note_pending(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        phone_number: Option<PhoneNumber>,
        seen: SystemTime,
    ) -> Result<(), StoreError> {
        self.write(Purpose::NewWork, |transaction| {
            note_sender(transaction, link, account, phone_number, seen)
        })
    }

    /// Saves the contact and takes them off the waiting list, in one change.
    ///
    /// # Errors
    /// Stores nothing when there is no room for it.
    pub fn approve(&mut self, link: LinkNumber, contact: &Contact) -> Result<(), StoreError> {
        let key = link.key(contact.account.bytes());
        self.write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::Contacts, &key, &contact_record(contact))?;
            transaction.delete_record(Collection::PendingSenders, &key)
        })
    }

    /// Removes the contact with all that was kept for the conversation, and then discards what
    /// still waits from them and stops what waits for them. No group lets them in afterwards, and
    /// one that reaches them holds them to the identity they had.
    ///
    /// Of `ours`, only the chat with oneself goes: its words are in every other chat too, and the
    /// sessions are with our own devices.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn remove_contact(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        account: AccountId,
        now: SystemTime,
    ) -> Result<Withdrawn, StoreError> {
        if account == ours {
            return self.remove_own_chat(link, ours, now);
        }
        let identity = self.contact(link, account)?.map(|contact| contact.identity);
        self.write(Purpose::Completion, |transaction| {
            revoke(transaction, ours, account)?;
            if let Some(identity) = identity {
                let key = Self::suspension_key(ours, account);
                transaction.put_record(Collection::MemberIdentities, &key, identity.bytes())?;
            }
            forget_sessions(transaction, link, account)?;
            forget_chat(transaction, link, account)?;
            transaction.delete_record(Collection::Contacts, &link.key(account.bytes()))
        })?;
        let mut withdrawn = Withdrawn {
            discarded_messages: self.withdraw(link, account, now)?,
            ..Withdrawn::default()
        };
        withdrawn.add(self.stop_chat_sends(link, account.into(), FailureReason::AccessRemoved)?);
        withdrawn.add(self.pause_audiences_with(link, account)?);
        Ok(withdrawn)
    }

    fn remove_own_chat(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        now: SystemTime,
    ) -> Result<Withdrawn, StoreError> {
        self.write(Purpose::Completion, |transaction| {
            forget_chat(transaction, link, ours)?;
            transaction.delete_record(Collection::Contacts, &link.key(ours.bytes()))
        })?;
        let mut withdrawn = Withdrawn {
            discarded_messages: self.withdraw_chat(link, ours.into(), now)?,
            ..Withdrawn::default()
        };
        withdrawn.add(self.stop_chat_sends(link, ours.into(), FailureReason::AccessRemoved)?);
        Ok(withdrawn)
    }

    /// Where the unresolved suspension of `contact` is kept while `ours` is linked.
    #[must_use]
    pub fn suspension_key(ours: AccountId, contact: AccountId) -> Vec<u8> {
        [ours.bytes().as_slice(), contact.bytes()].concat()
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_suspended(&self, ours: AccountId, contact: AccountId) -> Result<bool, StoreError> {
        let key = Self::suspension_key(ours, contact);
        self.read(|transaction| Ok(transaction.record(Collection::Suspensions, &key)?.is_some()))
    }

    /// The identity that caused the suspension of `contact`, when there is one.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not an identity.
    pub fn suspension(
        &self,
        ours: AccountId,
        contact: AccountId,
    ) -> Result<Option<Identity>, StoreError> {
        let key = Self::suspension_key(ours, contact);
        self.read(|transaction| transaction.record(Collection::Suspensions, &key))?
            .map(|seen| Identity::from_bytes(&seen).ok_or(StoreError::Unavailable))
            .transpose()
    }

    /// Saves the denial, and then discards what still waits from the contact.
    ///
    /// # Errors
    /// Fails when the denial cannot be saved, or what waits cannot be discarded.
    pub fn suspend(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        contact: AccountId,
        seen: Identity,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        let key = Self::suspension_key(ours, contact);
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Suspensions, &key, seen.bytes())
        })?;
        self.withdraw(link, contact, now)?;
        self.stop_chat_sends(link, contact.into(), FailureReason::IdentityChanged)?;
        self.stop_sends_to_groups_with(link, contact, FailureReason::IdentityChanged)?;
        Ok(())
    }

    /// Takes the identity of `contact` as verified and ends their suspension. What still waits
    /// from or for them belongs to the earlier identity and is discarded first.
    ///
    /// # Errors
    /// Fails when the data cannot be written, leaving the suspension in force.
    pub fn verify(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        contact: &Contact,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        // A failed or interrupted suspension may have left some of it.
        if self.is_suspended(ours, contact.account)? {
            self.withdraw(link, contact.account, now)?;
            self.stop_chat_sends(link, contact.account.into(), FailureReason::IdentityChanged)?;
        }
        let key = link.key(contact.account.bytes());
        let suspension = Self::suspension_key(ours, contact.account);
        self.write(Purpose::Completion, |transaction| {
            // They were made with the identity that is no longer trusted.
            forget_sessions(transaction, link, contact.account)?;
            forget_chat(transaction, link, contact.account)?;
            transaction.put_record(Collection::Contacts, &key, &contact_record(contact))?;
            transaction.delete_record(Collection::Suspensions, &suspension)
        })
    }
}
