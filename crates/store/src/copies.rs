//! The encrypted copies of accepted parts for our other devices, each tried once.
//!
//! A copy is kept under the key its part had. A copy that did not get through is only counted.

use std::time::SystemTime;

use sig_comm_core::account::DeviceId;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::retry::is_expired;
use sig_comm_core::send_state::{PartState, SendId, SyncCopy};
use sig_comm_core::submission::{DeviceMessage, MessageKind};

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader};
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const COPIES: Collection = Collection::SyncCopies;
const PARTS: Collection = Collection::OutgoingParts;
const STATE: Collection = Collection::SendState;
const FAILURES: &[u8] = b"sync-failures";

const fn kind_code(kind: MessageKind) -> u8 {
    match kind {
        MessageKind::FirstInSession => 0,
        MessageKind::InSession => 1,
        // A copy is always encrypted, so this code is never read back.
        MessageKind::Unencrypted => 2,
    }
}

fn kind_from(code: u8) -> Option<MessageKind> {
    [MessageKind::FirstInSession, MessageKind::InSession]
        .into_iter()
        .find(|&kind| kind_code(kind) == code)
}

fn copy_key(link: LinkNumber, send: SendId, number: u16) -> Vec<u8> {
    link.key(&send.part_key(number))
}

/// The state stands first, so that it can be changed without reading the rest.
fn copy_record(copy: &SyncCopy) -> Vec<u8> {
    let mut record = [
        &[PartState::Waiting.code(), RECORD_VERSION],
        copy.sent_milliseconds.to_be_bytes().as_slice(),
        &milliseconds_since_1970(copy.expires).to_be_bytes(),
    ]
    .concat();
    for message in &copy.messages {
        let length = u32::try_from(message.content.len()).unwrap_or(u32::MAX);
        record.extend([message.device.number(), kind_code(message.kind)]);
        record.extend(message.registration_id.to_be_bytes());
        record.extend(length.to_be_bytes());
        record.extend(&message.content);
    }
    record
}

fn message_from(reader: &mut Reader<'_>) -> Result<DeviceMessage, StoreError> {
    let damaged = StoreError::Unavailable;
    let [device, kind] = reader.take()?;
    let registration_id = reader.number()?;
    let length = usize::try_from(reader.number()?).map_err(|_cause| damaged)?;
    let (content, rest) = reader.0.split_at_checked(length).ok_or(damaged)?;
    reader.0 = rest;
    Ok(DeviceMessage {
        device: DeviceId::new(device).ok_or(damaged)?,
        registration_id,
        kind: kind_from(kind).ok_or(damaged)?,
        content: content.to_vec(),
    })
}

fn copy_from(
    link: LinkNumber,
    key: &[u8],
    value: &[u8],
) -> Result<(PartState, SyncCopy), StoreError> {
    let damaged = StoreError::Unavailable;
    let mut key = Reader(key.strip_prefix(link.key(&[]).as_slice()).ok_or(damaged)?);
    let send = SendId::from_bytes(key.take()?);
    let number = u16::from_be_bytes(key.take()?);
    let mut reader = Reader(value);
    let [state, version] = reader.take()?;
    let state = PartState::from_code(state).filter(|_| version == RECORD_VERSION);
    let sent_milliseconds = u64::from_be_bytes(reader.take()?);
    let expires = reader.time()?;
    let mut messages = Vec::new();
    while !reader.0.is_empty() {
        messages.push(message_from(&mut reader)?);
    }
    let copy = SyncCopy {
        send,
        number,
        sent_milliseconds,
        expires,
        messages,
    };
    Ok((state.ok_or(damaged)?, copy))
}

fn copies_of(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<(PartState, SyncCopy)>, StoreError> {
    transaction
        .records_with_prefix(COPIES, &link.key(&[]))?
        .iter()
        .map(|(key, value)| copy_from(link, key, value))
        .collect()
}

fn failures(transaction: &Transaction<'_>) -> Result<u64, StoreError> {
    transaction
        .record(STATE, FAILURES)?
        .map_or(Ok(0), |record| {
            Reader(&record).take().map(u64::from_be_bytes)
        })
}

fn count_failures(transaction: &mut Transaction<'_>, more: u64) -> Result<(), StoreError> {
    let count = failures(transaction)?.saturating_add(more);
    transaction.put_record(STATE, FAILURES, &count.to_be_bytes())
}

/// Moves the copy under `key` from one state to another. False when it is not in the first.
fn move_copy(
    transaction: &mut Transaction<'_>,
    key: &[u8],
    from: PartState,
    to: PartState,
) -> Result<bool, StoreError> {
    let Some(mut value) = transaction.record(COPIES, key)? else {
        return Ok(false);
    };
    match value.first_mut() {
        Some(state) if *state == from.code() => *state = to.code(),
        _ => return Ok(false),
    }
    transaction.put_record(COPIES, key, &value)?;
    Ok(true)
}

/// False when the parts and copies already take all the room there is for parts.
fn save_copy(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    copy: &SyncCopy,
) -> Result<bool, StoreError> {
    let taken = transaction.count_records(PARTS)? + transaction.count_records(COPIES)?;
    if taken >= PARTS.limit() {
        return Ok(false);
    }
    let key = copy_key(link, copy.send, copy.number);
    transaction.put_record(COPIES, &key, &copy_record(copy))?;
    Ok(true)
}

fn finish_copy(
    transaction: &mut Transaction<'_>,
    key: &[u8],
    is_synced: bool,
) -> Result<bool, StoreError> {
    let is_handed_over = transaction
        .record(COPIES, key)?
        .is_some_and(|value| value.first() == Some(&PartState::Attempting.code()));
    if !is_handed_over {
        return Ok(false);
    }
    transaction.delete_record(COPIES, key)?;
    if !is_synced {
        count_failures(transaction, 1)?;
    }
    Ok(true)
}

impl LinkChange<'_, '_> {
    /// Saves the copy of a part Signal accepted. False when there is no room for it.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn save_copy(&mut self, copy: &SyncCopy) -> Result<bool, StoreError> {
        let outcome = save_copy(self.transaction, self.link, copy);
        self.noted(outcome)
    }

    /// Marks a waiting copy as being with Signal, which is saved before it is sent.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn hand_over_copy(&mut self, send: SendId, number: u16) -> Result<bool, StoreError> {
        let key = copy_key(self.link, send, number);
        let outcome = move_copy(
            self.transaction,
            &key,
            PartState::Waiting,
            PartState::Attempting,
        );
        self.noted(outcome)
    }

    /// Takes back a copy that was handed over and that nobody submitted.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn return_copy(&mut self, send: SendId, number: u16) -> Result<bool, StoreError> {
        let key = copy_key(self.link, send, number);
        let outcome = move_copy(
            self.transaction,
            &key,
            PartState::Attempting,
            PartState::Waiting,
        );
        self.noted(outcome)
    }

    /// Removes a copy that was handed over, whatever became of it. One that is not known to have
    /// got through is counted.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn finish_copy(
        &mut self,
        send: SendId,
        number: u16,
        is_synced: bool,
    ) -> Result<bool, StoreError> {
        let key = copy_key(self.link, send, number);
        let outcome = finish_copy(self.transaction, &key, is_synced);
        self.noted(outcome)
    }

    /// Counts a copy that could not be made.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn count_sync_failure(&mut self) -> Result<(), StoreError> {
        let outcome = count_failures(self.transaction, 1);
        self.noted(outcome)
    }
}

impl Store {
    /// The copies of `link` still to be tried, in the order their messages were sent.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not such a copy.
    pub fn waiting_copies(&self, link: LinkNumber) -> Result<Vec<SyncCopy>, StoreError> {
        let kept = self.read(|transaction| copies_of(transaction, link))?;
        let mut waiting: Vec<SyncCopy> = kept
            .into_iter()
            .filter(|(state, _)| *state == PartState::Waiting)
            .map(|(_, copy)| copy)
            .collect();
        waiting.sort_by_key(|copy| copy.sent_milliseconds);
        Ok(waiting)
    }

    /// How many copies did not reach our other devices, as far as is known.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn sync_failures(&self) -> Result<u64, StoreError> {
        self.read(failures)
    }

    /// Removes and counts the copies of `link` that `is_lost` names, in as few changes as hold
    /// them.
    fn lose_copies(
        &mut self,
        link: LinkNumber,
        is_lost: impl Fn(PartState, &SyncCopy) -> bool,
    ) -> Result<(), StoreError> {
        let kept = self.read(|transaction| copies_of(transaction, link))?;
        if !kept.iter().any(|(state, copy)| is_lost(*state, copy)) {
            return Ok(());
        }
        while !self.write(Purpose::Completion, |transaction| {
            let mut lost = 0;
            let mut is_done = true;
            for (state, copy) in copies_of(transaction, link)? {
                if !is_lost(state, &copy) {
                    continue;
                }
                let key = copy_key(link, copy.send, copy.number);
                let bytes = key.len() + copy_record(&copy).len();
                // Room for the removal and for the count.
                if !transaction.has_room(2, bytes + size_of::<u64>() + FAILURES.len()) {
                    is_done = false;
                    break;
                }
                transaction.delete_record(COPIES, &key)?;
                lost += 1;
            }
            count_failures(transaction, lost)?;
            Ok(is_done)
        })? {}
        Ok(())
    }

    /// A copy whose answer can no longer arrive is never tried again.
    pub(crate) fn lose_interrupted_copies(&mut self, link: LinkNumber) -> Result<(), StoreError> {
        self.lose_copies(link, |state, _| state == PartState::Attempting)
    }

    /// Removes the copies of `link` whose time is up, and counts them.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn expire_copies(&mut self, link: LinkNumber, now: SystemTime) -> Result<(), StoreError> {
        self.lose_copies(link, |state, copy| {
            state == PartState::Waiting && is_expired(copy.expires, now)
        })
    }
}
