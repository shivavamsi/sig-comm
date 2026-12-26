//! The active link and the retirement of the one before it.
//!
//! Every record that belongs to a link starts its key with the link's number. The new link becomes
//! active in one change. What the earlier link left is out of reach from then on and is removed in
//! small changes, which the next start finishes after an interruption.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink, RecordKind};
use sig_comm_core::limits::{Collection, MAXIMUM_TRANSACTION_CHANGES};
use sig_comm_core::link::{AccountId, LinkNumber, RetirementSummary};
use sig_comm_core::send_state::{FailureReason, PartState, SEND_ID_BYTES, SendResult};

use crate::delivery::result_from;
use crate::outgoing::{save_result, state_and_event};
use crate::{Purpose, Store, StoreError, Transaction, unavailable};

const ACTIVE_LINK: &[u8] = b"link";
/// The link number that starts every key belonging to a link.
const NUMBER_BYTES: usize = 8;
const RECORD_VERSION: u8 = 1;

/// The link that is in force.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRecord {
    pub number: LinkNumber,
    pub credentials: Credentials,
    pub phone_identity: AccountId,
    /// Signal no longer accepts this device.
    pub is_removed: bool,
    /// Kept to the millisecond.
    pub linked_at: SystemTime,
}

impl LinkRecord {
    fn to_bytes(&self) -> Vec<u8> {
        [
            &[RECORD_VERSION, u8::from(self.is_removed)],
            self.number.value().to_be_bytes().as_slice(),
            &milliseconds_since_1970(self.linked_at).to_be_bytes(),
            self.credentials.account.bytes(),
            self.phone_identity.bytes(),
            &[self.credentials.device.number()],
            self.credentials.password.as_bytes(),
        ]
        .concat()
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self, StoreError> {
        let damaged = StoreError::Unavailable;
        let (&[version, is_removed], rest) = bytes.split_first_chunk().ok_or(damaged)?;
        let (number, rest) = rest.split_first_chunk().ok_or(damaged)?;
        let (linked_at, rest) = rest.split_first_chunk().ok_or(damaged)?;
        let (account, rest) = rest.split_first_chunk().ok_or(damaged)?;
        let (phone_identity, rest) = rest.split_first_chunk().ok_or(damaged)?;
        let (&device, password) = rest.split_first().ok_or(damaged)?;
        if version != RECORD_VERSION || is_removed > 1 {
            return Err(damaged);
        }
        Ok(Self {
            number: LinkNumber::saved(u64::from_be_bytes(*number)),
            credentials: Credentials {
                account: AccountId::from_bytes(*account),
                device: DeviceId::new(device).ok_or(damaged)?,
                password: String::from_utf8(password.to_vec()).map_err(unavailable)?,
            },
            phone_identity: AccountId::from_bytes(*phone_identity),
            is_removed: is_removed == 1,
            linked_at: SystemTime::UNIX_EPOCH
                + Duration::from_millis(u64::from_be_bytes(*linked_at)),
        })
    }
}

/// A time before 1970 is taken for 1970, and one too far off for the latest there is.
pub(crate) fn milliseconds_since_1970(time: SystemTime) -> u64 {
    let since = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

fn protocol_key(link: LinkNumber, kind: RecordKind, id: u32) -> Vec<u8> {
    let kind_and_id = [&[kind.stored_code()], id.to_be_bytes().as_slice()].concat();
    link.key(&kind_and_id)
}

fn active_link(transaction: &Transaction<'_>) -> Result<Option<LinkRecord>, StoreError> {
    transaction
        .record(Collection::Account, ACTIVE_LINK)?
        .map(|bytes| LinkRecord::from_bytes(&bytes))
        .transpose()
}

/// The sends that have parts in this link and no result yet.
fn unfinished_sends(transaction: &Transaction<'_>, link: LinkNumber) -> Result<usize, StoreError> {
    let prefix = link.key(&[]);
    let mut sends = BTreeSet::new();
    for (key, _) in transaction.records_with_prefix(Collection::OutgoingParts, &prefix)? {
        let send = key
            .get(NUMBER_BYTES..NUMBER_BYTES + SEND_ID_BYTES)
            .ok_or(StoreError::Unavailable)?;
        if transaction.record(Collection::Results, send)?.is_none() {
            sends.insert(send.to_vec());
        }
    }
    Ok(sends.len())
}

/// Gives the send that owns this part of an earlier link its result, unless it has one.
fn end_send(transaction: &mut Transaction<'_>, part_key: &[u8]) -> Result<(), StoreError> {
    let owner = part_key
        .get(..NUMBER_BYTES + SEND_ID_BYTES)
        .ok_or(StoreError::Unavailable)?;
    let send = owner.get(NUMBER_BYTES..).ok_or(StoreError::Unavailable)?;
    if transaction.record(Collection::Results, send)?.is_some() {
        return Ok(());
    }
    let parts = transaction
        .records_with_prefix(Collection::OutgoingParts, owner)?
        .iter()
        .map(|(_, value)| state_and_event(value))
        .collect::<Option<Vec<_>>>()
        .ok_or(StoreError::Unavailable)?;
    let &(_, event) = parts.first().ok_or(StoreError::Unavailable)?;
    let states: Vec<PartState> = parts.iter().map(|&(state, _)| state).collect();
    let result = SendResult::ending(&states, FailureReason::Relinked);
    save_result(transaction, send, event, result)
}

/// A result that no app will take over must not stay among the results of sends.
fn forget_result_of(transaction: &mut Transaction<'_>, key: &[u8]) -> Result<(), StoreError> {
    let Some(value) = transaction.record(Collection::AppResults, key)? else {
        return Ok(());
    };
    transaction.delete_record(Collection::Results, result_from(&value)?.send.bytes())
}

/// Removes as much of what came before `link` as one change holds. True once nothing is left.
fn retire_some(transaction: &mut Transaction<'_>, link: LinkNumber) -> Result<bool, StoreError> {
    let bound = link.key(&[]);
    let retired = Collection::ALL
        .into_iter()
        .filter(|collection| collection.is_retired_on_relink());
    for collection in retired {
        let stale = transaction.records_below(collection, &bound, MAXIMUM_TRANSACTION_CHANGES)?;
        for (key, length) in &stale {
            // Room for the removal, and for the result a send may need first.
            if !transaction.has_room(2, key.len() + length + key.len()) {
                return Ok(false);
            }
            if collection == Collection::OutgoingParts {
                end_send(transaction, key)?;
            }
            if collection == Collection::AppResults {
                forget_result_of(transaction, key)?;
            }
            // Its send was ended above, or earlier, and no app will ask for the result.
            if collection == Collection::AppSends {
                let send = key.get(NUMBER_BYTES..).ok_or(StoreError::Unavailable)?;
                transaction.delete_record(Collection::Results, send)?;
            }
            transaction.delete_record(collection, key)?;
        }
        if stale.len() == MAXIMUM_TRANSACTION_CHANGES {
            return Ok(false);
        }
    }
    Ok(true)
}

impl Store {
    /// # Errors
    /// Fails when the data cannot be read or is not a link.
    pub fn link(&self) -> Result<Option<LinkRecord>, StoreError> {
        self.read(active_link)
    }

    /// What a new link would retire, when there is a link.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn retirement_summary(&self) -> Result<Option<RetirementSummary>, StoreError> {
        self.read(|transaction| {
            let Some(link) = active_link(transaction)? else {
                return Ok(None);
            };
            Ok(Some(RetirementSummary {
                approvals: transaction.count_records(Collection::Contacts)?
                    + transaction.count_records(Collection::Groups)?,
                waiting_events: transaction.count_records(Collection::IncomingMessages)?,
                unfinished_sends: unfinished_sends(transaction, link.number)?,
            }))
        })
    }

    /// Makes `new` the active link in one change, then retires what came before it.
    ///
    /// # Errors
    /// The earlier link stays active when the change fails. A failure while retiring leaves the new
    /// link active, and [`Self::retire_earlier_links`] finishes.
    pub fn activate(
        &mut self,
        new: &NewLink,
        linked_at: SystemTime,
    ) -> Result<LinkNumber, StoreError> {
        let number = self.write(Purpose::Completion, |transaction| {
            let previous = active_link(transaction)?.map(|link| link.number);
            let number = LinkNumber::following(previous);
            let link = LinkRecord {
                number,
                credentials: new.credentials.clone(),
                phone_identity: new.phone_identity,
                is_removed: false,
                linked_at,
            };
            transaction.put_record(Collection::Account, ACTIVE_LINK, &link.to_bytes())?;
            for record in &new.records {
                let key = protocol_key(number, record.kind, record.id);
                transaction.put_record(Collection::ProtocolRecords, &key, &record.content)?;
            }
            Ok(number)
        })?;
        self.retire_earlier_links()?;
        Ok(number)
    }

    /// Removes whatever earlier links left. Safe to repeat.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn retire_earlier_links(&mut self) -> Result<(), StoreError> {
        let Some(link) = self.link()? else {
            return Ok(());
        };
        while !self.write(Purpose::Completion, |transaction| {
            retire_some(transaction, link.number)
        })? {}
        Ok(())
    }

    /// Records that Signal no longer accepts the device of `link`. A report about an earlier link
    /// changes nothing.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn mark_removed(&mut self, link: LinkNumber) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            let Some(mut active) = active_link(transaction)? else {
                return Ok(());
            };
            if active.number != link {
                return Ok(());
            }
            active.is_removed = true;
            transaction.put_record(Collection::Account, ACTIVE_LINK, &active.to_bytes())
        })
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn protocol_record(
        &self,
        link: LinkNumber,
        kind: RecordKind,
        id: u32,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let key = protocol_key(link, kind, id);
        self.read(|transaction| transaction.record(Collection::ProtocolRecords, &key))
    }
}
