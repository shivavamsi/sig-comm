//! What a received message leaves behind: an event that waits for its app, a count of what was
//! discarded and what is known of the chat.
//!
//! Events are kept in the order they were saved. An index by Signal's ID tells which of them a
//! delivery made and who sent each, without reading any text.

use std::time::SystemTime;

use sig_comm_core::admission::DiscardReason;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::protocol_records::RecordKey;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact};

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader, record_key};
use crate::trust::contact_from;
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const EVENTS: Collection = Collection::IncomingMessages;
const INDEX: Collection = Collection::IncomingIndex;
const TIMERS: Collection = Collection::ChatTimers;
const RATES: Collection = Collection::SenderRates;
const COUNTERS: Collection = Collection::DiscardCounters;
/// An event may be 64 KiB, so few fit into one change.
const WITHDRAWN_AT_ONCE: usize = 10;

/// How often something was discarded for one reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscardCount {
    pub reason: DiscardReason,
    pub count: u64,
    pub last: SystemTime,
}

fn damaged<Cause>(_cause: Cause) -> StoreError {
    StoreError::Unavailable
}

fn version_one(value: &[u8]) -> Result<Reader<'_>, StoreError> {
    let mut reader = Reader(value);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    Ok(reader)
}

fn event_record(event: &IncomingEvent) -> Vec<u8> {
    let sent_at = event.sent_at.map(milliseconds_since_1970);
    let mut record = vec![RECORD_VERSION];
    record.extend(event.id.bytes());
    record.extend(event.server_id.bytes());
    record.extend(event.sender.bytes());
    record.extend(event.approval.bytes());
    record.push(u8::from(sent_at.is_some()));
    record.extend(sent_at.unwrap_or(0).to_be_bytes());
    record.extend(milliseconds_since_1970(event.received_at).to_be_bytes());
    record.extend(event.text.as_str().as_bytes());
    record
}

fn event_from(value: &[u8]) -> Result<IncomingEvent, StoreError> {
    let mut reader = version_one(value)?;
    let id = EventId::from_bytes(reader.take()?);
    let server_id = ServerId::from_bytes(reader.take()?);
    let sender = AccountId::from_bytes(reader.take()?);
    let approval = ApprovalId::from_bytes(reader.take()?);
    let [has_sent_at] = reader.take()?;
    let sent_at = reader.time()?;
    let received_at = reader.time()?;
    let text = String::from_utf8(reader.0.to_vec()).map_err(damaged)?;
    Ok(IncomingEvent {
        id,
        server_id,
        sender,
        approval,
        sent_at: (has_sent_at != 0).then_some(sent_at),
        received_at,
        text: TextMessage::new(text).ok_or(StoreError::Unavailable)?,
    })
}

/// One waiting event, as the index knows it.
struct Entry {
    key: Vec<u8>,
    sequence: u64,
    sender: AccountId,
}

fn index(transaction: &Transaction<'_>, link: LinkNumber) -> Result<Vec<Entry>, StoreError> {
    transaction
        .records_with_prefix(INDEX, &link.key(&[]))?
        .into_iter()
        .map(|(key, value)| {
            let mut reader = Reader(&value);
            Ok(Entry {
                key,
                sequence: u64::from_be_bytes(reader.take()?),
                sender: AccountId::from_bytes(reader.take()?),
            })
        })
        .collect()
}

fn event_key(link: LinkNumber, sequence: u64) -> Vec<u8> {
    link.key(&sequence.to_be_bytes())
}

fn save_event(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    event: &IncomingEvent,
) -> Result<(), StoreError> {
    let last = index(transaction, link)?
        .iter()
        .map(|entry| entry.sequence)
        .max();
    let sequence = last.map_or(1, |last| last.saturating_add(1));
    transaction.put_record(EVENTS, &event_key(link, sequence), &event_record(event))?;
    let entry = [sequence.to_be_bytes().as_slice(), event.sender.bytes()].concat();
    transaction.put_record(INDEX, &link.key(event.server_id.bytes()), &entry)
}

fn counter_from(reason: DiscardReason, value: &[u8]) -> Result<DiscardCount, StoreError> {
    let mut reader = version_one(value)?;
    Ok(DiscardCount {
        reason,
        count: u64::from_be_bytes(reader.take()?),
        last: reader.time()?,
    })
}

fn count(
    transaction: &mut Transaction<'_>,
    reason: DiscardReason,
    how_many: u64,
    at: SystemTime,
) -> Result<(), StoreError> {
    let key = [reason.stored_code()];
    let before = match transaction.record(COUNTERS, &key)? {
        Some(value) => counter_from(reason, &value)?.count,
        None => 0,
    };
    let record = [
        &[RECORD_VERSION],
        before.saturating_add(how_many).to_be_bytes().as_slice(),
        &milliseconds_since_1970(at).to_be_bytes(),
    ]
    .concat();
    transaction.put_record(COUNTERS, &key, &record)
}

fn timer_from(value: &[u8]) -> Result<ChatTimer, StoreError> {
    let mut reader = version_one(value)?;
    Ok(ChatTimer {
        seconds: reader.number()?,
        version: reader.number()?,
    })
}

fn chat_timer(
    transaction: &Transaction<'_>,
    link: LinkNumber,
    account: AccountId,
) -> Result<Option<ChatTimer>, StoreError> {
    transaction
        .record(TIMERS, &link.key(account.bytes()))?
        .map(|value| timer_from(&value))
        .transpose()
}

fn times_from(value: &[u8]) -> Result<Vec<SystemTime>, StoreError> {
    let mut reader = version_one(value)?;
    let mut times = Vec::new();
    while !reader.0.is_empty() {
        times.push(reader.time()?);
    }
    Ok(times)
}

/// Removes the timer and the recent times of a chat whose contact is gone or has changed.
pub(crate) fn forget_chat(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    account: AccountId,
) -> Result<(), StoreError> {
    let key = link.key(account.bytes());
    transaction.delete_record(TIMERS, &key)?;
    transaction.delete_record(RATES, &key)?;
    let addressed = record_key(link, RecordKey::WritesToPhoneNumber(account));
    transaction.delete_record(Collection::ProtocolRecords, &addressed)
}

impl LinkChange<'_, '_> {
    /// The contact with `account`, read inside the change that acts on the answer.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a contact.
    pub fn contact(&self, account: AccountId) -> Result<Option<Contact>, StoreError> {
        let key = self.link.key(account.bytes());
        let outcome = self
            .transaction
            .record(Collection::Contacts, &key)
            .and_then(|value| {
                value
                    .map(|value| contact_from(account, &value).ok_or(StoreError::Unavailable))
                    .transpose()
            });
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be read.
    pub fn is_suspended(&self, ours: AccountId, contact: AccountId) -> Result<bool, StoreError> {
        let key = Store::suspension_key(ours, contact);
        let outcome = self.transaction.record(Collection::Suspensions, &key);
        self.noted(outcome).map(|record| record.is_some())
    }

    /// # Errors
    /// Fails when there is no room or the data cannot be written.
    pub fn save_event(&mut self, event: &IncomingEvent) -> Result<(), StoreError> {
        let outcome = save_event(self.transaction, self.link, event);
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn count_discard(
        &mut self,
        reason: DiscardReason,
        at: SystemTime,
    ) -> Result<(), StoreError> {
        let outcome = count(self.transaction, reason, 1, at);
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a timer.
    pub fn chat_timer(&self, account: AccountId) -> Result<Option<ChatTimer>, StoreError> {
        self.noted(chat_timer(self.transaction, self.link, account))
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_chat_timer(
        &mut self,
        account: AccountId,
        timer: ChatTimer,
    ) -> Result<(), StoreError> {
        let record = [
            &[RECORD_VERSION],
            timer.seconds.to_be_bytes().as_slice(),
            &timer.version.to_be_bytes(),
        ]
        .concat();
        let key = self.link.key(account.bytes());
        let outcome = self.transaction.put_record(TIMERS, &key, &record);
        self.noted(outcome)
    }

    /// When the recent messages taken from `account` arrived.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a list of times.
    pub fn accepted_times(&self, account: AccountId) -> Result<Vec<SystemTime>, StoreError> {
        let key = self.link.key(account.bytes());
        let outcome = self
            .transaction
            .record(RATES, &key)
            .and_then(|value| value.map_or(Ok(Vec::new()), |value| times_from(&value)));
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_accepted_times(
        &mut self,
        account: AccountId,
        times: &[SystemTime],
    ) -> Result<(), StoreError> {
        let mut record = vec![RECORD_VERSION];
        for time in times {
            record.extend(milliseconds_since_1970(*time).to_be_bytes());
        }
        let key = self.link.key(account.bytes());
        let outcome = self.transaction.put_record(RATES, &key, &record);
        self.noted(outcome)
    }
}

impl Store {
    /// The events of `link` that wait for their app, in the order they were saved.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not such an event.
    pub fn waiting_events(&self, link: LinkNumber) -> Result<Vec<IncomingEvent>, StoreError> {
        self.read(|transaction| transaction.records_with_prefix(EVENTS, &link.key(&[])))?
            .iter()
            .map(|(_, value)| event_from(value))
            .collect()
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a timer.
    pub fn chat_timer(
        &self,
        link: LinkNumber,
        account: AccountId,
    ) -> Result<Option<ChatTimer>, StoreError> {
        self.read(|transaction| chat_timer(transaction, link, account))
    }

    /// What has been discarded, one entry for each reason that occurred.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a count.
    pub fn discards(&self) -> Result<Vec<DiscardCount>, StoreError> {
        self.read(|transaction| transaction.records_with_prefix(COUNTERS, &[]))?
            .iter()
            .map(|(key, value)| {
                let reason = DiscardReason::ALL
                    .into_iter()
                    .find(|reason| key.as_slice() == [reason.stored_code()])
                    .ok_or(StoreError::Unavailable)?;
                counter_from(reason, value)
            })
            .collect()
    }

    /// Counts a discard that nothing else is saved with. It may use the reserve, as a count takes
    /// no more room once it exists.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn record_discard(
        &mut self,
        reason: DiscardReason,
        at: SystemTime,
    ) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            count(transaction, reason, 1, at)
        })
    }

    /// Discards and counts the waiting events of `account`, in as many changes as they need.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving some still waiting.
    pub fn withdraw(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        let entries: Vec<Entry> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .filter(|entry| entry.sender == account)
            .collect();
        for chunk in entries.chunks(WITHDRAWN_AT_ONCE) {
            self.write(Purpose::Completion, |transaction| {
                for entry in chunk {
                    transaction.delete_record(EVENTS, &event_key(link, entry.sequence))?;
                    transaction.delete_record(INDEX, &entry.key)?;
                }
                let withdrawn = u64::try_from(chunk.len()).map_err(damaged)?;
                count(transaction, DiscardReason::Withdrawn, withdrawn, now)
            })?;
        }
        Ok(())
    }

    /// Withdraws whatever waits from someone who is not a contact in good standing, which is what
    /// a stop between a change of trust and its withdrawal would leave.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn withdraw_untrusted(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        let mut senders: Vec<AccountId> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .map(|entry| entry.sender)
            .collect();
        senders.sort_unstable_by_key(|sender| *sender.bytes());
        senders.dedup();
        for sender in senders {
            if self.contact(link, sender)?.is_none() || self.is_suspended(ours, sender)? {
                self.withdraw(link, sender, now)?;
            }
        }
        self.stop_untrusted_sends(link, ours)
    }
}
