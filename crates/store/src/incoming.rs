//! What a received message leaves behind: an event that waits for its app, a count of what was
//! discarded and what is known of the chat.
//!
//! Events are kept in the order they were saved. An index by Signal's ID tells which of them a
//! delivery made and who sent each, without reading any text.

use std::time::SystemTime;

use sig_comm_core::admission::DiscardReason;
use sig_comm_core::assignment::{AssignmentId, Routes};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::RecordKey;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact};
use sig_comm_core::withdrawal::still_covered;

use crate::account::milliseconds_since_1970;
use crate::assignments::put_routes;
use crate::delivery::{Owner, last_result_place, remember};
use crate::protocol::{LinkChange, Reader, record_key};
use crate::trust::contact_from;
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
/// Events name their assignment from this version on.
const EVENT_VERSION: u8 = 2;
/// And their chat, where that is not the sender's own: a group, or whom the owner wrote to.
const CHAT_EVENT_VERSION: u8 = 3;
const EVENTS: Collection = Collection::IncomingMessages;
const INDEX: Collection = Collection::IncomingIndex;
const TIMERS: Collection = Collection::ChatTimers;
const RATES: Collection = Collection::SenderRates;
const COUNTERS: Collection = Collection::DiscardCounters;
/// An event may be 64 KiB, so few fit into one change.
const WITHDRAWN_AT_ONCE: usize = 10;
/// Stands for no app: what has it is already counted and waits only to be cleared.
const RETIRED: AssignmentId = AssignmentId::from_bytes([0xff; 16]);

/// Stands where a reason's code does, in the key of the count of messages that could not be read
/// and were not asked for again.
const REPAIR_FAILURES: u8 = 0;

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
    let names_its_chat = event.chat != ChatId::from(event.sender);
    let version = if names_its_chat {
        CHAT_EVENT_VERSION
    } else {
        EVENT_VERSION
    };
    let mut record = vec![version];
    record.extend(event.id.bytes());
    record.extend(event.server_id.bytes());
    record.extend(event.sender.bytes());
    record.extend(event.approval.bytes());
    record.extend(assignment_bytes(event.assignment));
    if names_its_chat {
        record.extend(event.chat.bytes());
    }
    record.push(u8::from(sent_at.is_some()));
    record.extend(sent_at.unwrap_or(0).to_be_bytes());
    record.extend(milliseconds_since_1970(event.received_at).to_be_bytes());
    record.extend(event.text.as_str().as_bytes());
    record
}

/// All zeros stand for none, as no random ID is.
fn assignment_bytes(assignment: Option<AssignmentId>) -> [u8; 16] {
    assignment.map_or([0; 16], |id| *id.bytes())
}

fn assignment_from(bytes: [u8; 16]) -> Option<AssignmentId> {
    (bytes != [0; 16]).then(|| AssignmentId::from_bytes(bytes))
}

pub(crate) fn event_from(value: &[u8]) -> Result<IncomingEvent, StoreError> {
    let mut reader = Reader(value);
    let [version] = reader.take()?;
    if !(RECORD_VERSION..=CHAT_EVENT_VERSION).contains(&version) {
        return Err(StoreError::Unavailable);
    }
    let id = EventId::from_bytes(reader.take()?);
    let server_id = ServerId::from_bytes(reader.take()?);
    let sender = AccountId::from_bytes(reader.take()?);
    let approval = ApprovalId::from_bytes(reader.take()?);
    let assignment = if version == RECORD_VERSION {
        None
    } else {
        assignment_from(reader.take()?)
    };
    let chat = if version == CHAT_EVENT_VERSION {
        ChatId::from_bytes(reader.take()?)
    } else {
        ChatId::from(sender)
    };
    let [has_sent_at] = reader.take()?;
    let sent_at = reader.time()?;
    let received_at = reader.time()?;
    let text = String::from_utf8(reader.0.to_vec()).map_err(damaged)?;
    Ok(IncomingEvent {
        id,
        server_id,
        sender,
        chat,
        approval,
        assignment,
        sent_at: (has_sent_at != 0).then_some(sent_at),
        received_at,
        text: TextMessage::new(text).ok_or(StoreError::Unavailable)?,
    })
}

/// One waiting event, as the index knows it.
pub(crate) struct Entry {
    pub(crate) key: Vec<u8>,
    pub(crate) sequence: u64,
    pub(crate) sender: AccountId,
    pub(crate) chat: ChatId,
    /// Of the text. Zero for one saved before apps existed, which counts only as a place.
    bytes: u32,
    pub(crate) assignment: Option<AssignmentId>,
    /// Absent for one saved before apps existed, until it is tied to an assignment.
    pub(crate) event: Option<EventId>,
}

impl Entry {
    fn record(&self) -> Vec<u8> {
        let apart = (self.chat != ChatId::from(self.sender)).then_some(&self.chat);
        [
            self.sequence.to_be_bytes().as_slice(),
            self.sender.bytes(),
            &self.bytes.to_be_bytes(),
            &assignment_bytes(self.assignment),
            self.event.as_ref().map_or(&[][..], |event| event.bytes()),
            apart.map_or(&[][..], |chat| chat.bytes()),
        ]
        .concat()
    }
}

/// How much room one waiting text takes, and whose it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WaitingText {
    /// Its place among what waits: a lower one was saved earlier.
    pub sequence: u64,
    pub chat: ChatId,
    pub assignment: Option<AssignmentId>,
    pub bytes: u64,
}

pub(crate) fn index(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<Entry>, StoreError> {
    transaction
        .records_with_prefix(INDEX, &link.key(&[]))?
        .into_iter()
        .map(|(key, value)| {
            let mut reader = Reader(&value);
            let sequence = u64::from_be_bytes(reader.take()?);
            let sender = AccountId::from_bytes(reader.take()?);
            let (bytes, assignment, event) = if reader.0.is_empty() {
                (0, None, None)
            } else {
                let bytes = u32::from_be_bytes(reader.take()?);
                let assignment = assignment_from(reader.take()?);
                let event = EventId::from_bytes(reader.take()?);
                (bytes, assignment, Some(event))
            };
            let chat = if reader.0.is_empty() {
                ChatId::from(sender)
            } else {
                ChatId::from_bytes(reader.take()?)
            };
            Ok(Entry {
                key,
                sequence,
                sender,
                chat,
                bytes,
                assignment,
                event,
            })
        })
        .collect()
}

pub(crate) fn event_key(link: LinkNumber, sequence: u64) -> Vec<u8> {
    link.key(&sequence.to_be_bytes())
}

fn save_event(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    event: &IncomingEvent,
    listeners: &[(AssignmentId, EventId)],
) -> Result<(), StoreError> {
    let last = index(transaction, link)?
        .iter()
        .map(|entry| entry.sequence)
        .max()
        .max(last_result_place(transaction, link)?);
    let sequence = last.map_or(1, |last| last.saturating_add(1));
    transaction.put_record(EVENTS, &event_key(link, sequence), &event_record(event))?;
    let mut entry = Entry {
        key: link.key(event.server_id.bytes()),
        sequence,
        sender: event.sender,
        chat: event.chat,
        bytes: u32::try_from(event.text.as_str().len()).map_err(damaged)?,
        assignment: event.assignment,
        event: Some(event.id),
    };
    transaction.put_record(INDEX, &entry.key, &entry.record())?;
    // Share one body even for sixteen listeners reading a maximum-size message.
    for &(assignment, id) in listeners {
        entry.assignment = Some(assignment);
        entry.event = Some(id);
        let key = [entry.key.as_slice(), id.bytes()].concat();
        transaction.put_record(INDEX, &key, &entry.record())?;
    }
    Ok(())
}

impl Entry {
    pub(crate) fn remove(
        &self,
        transaction: &mut Transaction<'_>,
        link: LinkNumber,
    ) -> Result<(), StoreError> {
        transaction.delete_record(INDEX, &self.key)?;
        // All recipients share the link and 16-byte server ID prefix.
        let prefix = self
            .key
            .get(..link.key(&[0; 16]).len())
            .ok_or(StoreError::Unavailable)?;
        if transaction.records_with_prefix(INDEX, prefix)?.is_empty() {
            transaction.delete_record(EVENTS, &event_key(link, self.sequence))?;
        }
        Ok(())
    }
}

fn waiting_sizes(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<WaitingText>, StoreError> {
    let entries = index(transaction, link)?;
    Ok(entries
        .into_iter()
        .map(|entry| WaitingText {
            sequence: entry.sequence,
            chat: entry.chat,
            assignment: entry.assignment,
            bytes: u64::from(entry.bytes),
        })
        .collect())
}

fn counter_from(reason: DiscardReason, value: &[u8]) -> Result<DiscardCount, StoreError> {
    let mut reader = version_one(value)?;
    Ok(DiscardCount {
        reason,
        count: u64::from_be_bytes(reader.take()?),
        last: reader.time()?,
    })
}

/// Adds to the total once and to each app whose chat it was.
fn count(
    transaction: &mut Transaction<'_>,
    code: u8,
    apps: &[&Name],
    how_many: u64,
    at: SystemTime,
) -> Result<(), StoreError> {
    let in_all = vec![code];
    let keys = std::iter::once(in_all).chain(
        apps.iter()
            .map(|app| [&[code], app.as_str().as_bytes()].concat()),
    );
    for key in keys {
        let before = match transaction.record(COUNTERS, &key)? {
            Some(value) => version_one(&value)?.take().map(u64::from_be_bytes)?,
            None => 0,
        };
        let record = [
            &[RECORD_VERSION],
            before.saturating_add(how_many).to_be_bytes().as_slice(),
            &milliseconds_since_1970(at).to_be_bytes(),
        ]
        .concat();
        transaction.put_record(COUNTERS, &key, &record)?;
    }
    Ok(())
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

    /// The room waiting texts take, read inside the change that may add to it.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn waiting_sizes(&self) -> Result<Vec<WaitingText>, StoreError> {
        self.noted(waiting_sizes(self.transaction, self.link))
    }

    /// # Errors
    /// Fails when there is no room or the data cannot be written.
    pub fn save_event(&mut self, event: &IncomingEvent) -> Result<(), StoreError> {
        self.save_for_listeners(event, &[])
    }

    /// Save the first event and the other listeners' independent claims to its text.
    ///
    /// # Errors
    /// Fails if the body or any listener's event cannot be saved.
    pub fn save_for_listeners(
        &mut self,
        event: &IncomingEvent,
        listeners: &[(AssignmentId, EventId)],
    ) -> Result<(), StoreError> {
        let outcome = save_event(self.transaction, self.link, event, listeners);
        self.noted(outcome)
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn count_discard(
        &mut self,
        reason: DiscardReason,
        apps: &[&Name],
        at: SystemTime,
    ) -> Result<(), StoreError> {
        let outcome = count(self.transaction, reason.stored_code(), apps, 1, at);
        self.noted(outcome)
    }

    /// Counts a message that could not be read and was not asked for again.
    ///
    /// # Errors
    /// Fails when the data cannot be written.
    pub fn count_repair_failure(
        &mut self,
        apps: &[&Name],
        at: SystemTime,
    ) -> Result<(), StoreError> {
        let outcome = count(self.transaction, REPAIR_FAILURES, apps, 1, at);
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
        self.discards_counted_for(&[])
    }

    /// What has been discarded from the chats of `app` while it had them.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a count.
    pub fn app_discards(&self, app: &Name) -> Result<Vec<DiscardCount>, StoreError> {
        self.discards_counted_for(app.as_str().as_bytes())
    }

    fn discards_counted_for(&self, app: &[u8]) -> Result<Vec<DiscardCount>, StoreError> {
        self.read(|transaction| transaction.records_with_prefix(COUNTERS, &[]))?
            .iter()
            .filter_map(|(key, value)| {
                let (&code, name) = key.split_first()?;
                (code != REPAIR_FAILURES && name == app).then_some((code, value))
            })
            .map(|(code, value)| {
                let reason = DiscardReason::ALL
                    .into_iter()
                    .find(|reason| reason.stored_code() == code)
                    .ok_or(StoreError::Unavailable)?;
                counter_from(reason, value)
            })
            .collect()
    }

    /// How many messages could not be read and were not asked for again: in the chats of `app`,
    /// or in all.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a count.
    pub fn repair_failures(&self, app: Option<&Name>) -> Result<u64, StoreError> {
        let name = app.map_or_else(Vec::new, |app| app.as_str().as_bytes().to_vec());
        let key = [&[REPAIR_FAILURES], name.as_slice()].concat();
        self.read(|transaction| transaction.record(COUNTERS, &key))?
            .map_or(Ok(0), |value| {
                version_one(&value)?.take().map(u64::from_be_bytes)
            })
    }

    /// Forgets the counts of apps that are not among `apps`, so that they cannot pile up.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn forget_counts_outside(&mut self, apps: &[Name]) -> Result<(), StoreError> {
        let gone: Vec<Vec<u8>> = self
            .read(|transaction| transaction.records_with_prefix(COUNTERS, &[]))?
            .into_iter()
            .map(|(key, _)| key)
            .filter(|key| {
                key.get(1..).is_some_and(|name| {
                    !name.is_empty() && !apps.iter().any(|app| app.as_str().as_bytes() == name)
                })
            })
            .collect();
        self.write(Purpose::Completion, |transaction| {
            gone.iter()
                .try_for_each(|key| transaction.delete_record(COUNTERS, key))
        })
    }

    /// When the waiting text at `sequence` arrived.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not a text.
    pub fn received_at(
        &self,
        link: LinkNumber,
        sequence: u64,
    ) -> Result<Option<SystemTime>, StoreError> {
        self.read(|transaction| transaction.record(EVENTS, &event_key(link, sequence)))?
            .map(|value| event_from(&value).map(|event| event.received_at))
            .transpose()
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
            count(transaction, reason.stored_code(), &[], 1, at)
        })
    }

    /// Discards and counts the waiting events that `account` wrote or that are in its chat, in as
    /// many changes as they need, and returns how many they were.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving some still waiting.
    pub fn withdraw(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        now: SystemTime,
    ) -> Result<u64, StoreError> {
        self.withdraw_where(link, now, |entry| {
            entry.sender == account || entry.chat == ChatId::from(account)
        })
    }

    /// Takes what `ours` wrote from every app that `is_silent` and, in the same change, saves
    /// `routes`. Nothing is written when there is nothing to take. Such a copy is owed no longer, is counted, and counts as taken over, so that a
    /// late acknowledgement of it is answered. Its text is cleared with what no assignment covers,
    /// as [`Self::withdraw_unrouted`] does. Returns how many copies there were.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, having changed nothing.
    pub fn retire_own(
        &mut self,
        link: LinkNumber,
        routes: &Routes,
        ours: AccountId,
        is_silent: impl Fn(&Name) -> bool,
        now: SystemTime,
    ) -> Result<u64, StoreError> {
        let retired: Vec<(Entry, &Name)> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .filter(|entry| entry.sender == ours)
            .filter_map(|entry| {
                let id = entry.assignment?;
                let app = &routes.assignments.iter().find(|held| held.id == id)?.app;
                is_silent(app).then_some((entry, app))
            })
            .collect();
        let how_many = u64::try_from(retired.len()).map_err(damaged)?;
        if retired.is_empty() {
            return Ok(0);
        }
        // Only index records and counts change, so that all of it fits into one change.
        self.write(Purpose::Completion, |transaction| {
            put_routes(transaction, link, routes)?;
            for (mut entry, app) in retired {
                entry.assignment = Some(RETIRED);
                transaction.put_record(INDEX, &entry.key, &entry.record())?;
                count(
                    transaction,
                    DiscardReason::Withdrawn.stored_code(),
                    &[app],
                    1,
                    now,
                )?;
                if let Some((binding, event)) = routes.binding(app).zip(entry.event) {
                    let owner = Owner {
                        scope: &binding.scope,
                        assignments: &[],
                        chat: None,
                    };
                    remember(transaction, link, &owner, entry.chat, event, now)?;
                }
            }
            Ok(())
        })?;
        Ok(how_many)
    }

    /// Discards and counts the events whose assignment is no longer among `routes`. One that never
    /// had any waits for its chat's first.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving some still waiting.
    pub fn withdraw_unrouted(
        &mut self,
        link: LinkNumber,
        routes: &Routes,
        now: SystemTime,
    ) -> Result<u64, StoreError> {
        self.withdraw_where(link, now, |entry| {
            entry
                .assignment
                .is_some_and(|id| !still_covered(routes, id))
        })
    }

    pub(crate) fn withdraw_where(
        &mut self,
        link: LinkNumber,
        now: SystemTime,
        is_withdrawn: impl Fn(&Entry) -> bool,
    ) -> Result<u64, StoreError> {
        let entries: Vec<Entry> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .filter(|entry| is_withdrawn(entry))
            .collect();
        let is_counted = |entry: &&Entry| entry.assignment != Some(RETIRED);
        // An app is told of what it loses in a chat that it still has.
        let routes = self.routes(link)?;
        for chunk in entries.chunks(WITHDRAWN_AT_ONCE) {
            self.write(Purpose::Completion, |transaction| {
                for entry in chunk {
                    entry.remove(transaction, link)?;
                    if !is_counted(&entry) {
                        continue;
                    }
                    let app = routes
                        .assignments
                        .iter()
                        .find(|assignment| Some(assignment.id) == entry.assignment)
                        .map(|assignment| &assignment.app);
                    count(
                        transaction,
                        DiscardReason::Withdrawn.stored_code(),
                        &app.into_iter().collect::<Vec<_>>(),
                        1,
                        now,
                    )?;
                }
                Ok(())
            })?;
        }
        u64::try_from(entries.iter().filter(is_counted).count()).map_err(damaged)
    }

    /// Gives each event that was saved before apps existed the assignment of its chat, if the
    /// chat has one now.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving some untied.
    pub fn tie_events(&mut self, link: LinkNumber, routes: &Routes) -> Result<(), StoreError> {
        let untied: Vec<(Entry, AssignmentId)> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .filter(|entry| entry.assignment.is_none())
            .filter_map(|entry| {
                let id = routes.assignment_of(entry.chat)?.id;
                Some((entry, id))
            })
            .collect();
        for (mut entry, id) in untied {
            // One at a time, because a text may be large.
            self.write(Purpose::Completion, |transaction| {
                let key = event_key(link, entry.sequence);
                let Some(value) = transaction.record(EVENTS, &key)? else {
                    return Ok(());
                };
                let mut event = event_from(&value)?;
                event.assignment = Some(id);
                entry.assignment = Some(id);
                entry.event = Some(event.id);
                entry.bytes = u32::try_from(event.text.as_str().len()).map_err(damaged)?;
                transaction.put_record(EVENTS, &key, &event_record(&event))?;
                transaction.put_record(INDEX, &entry.key, &entry.record())
            })?;
        }
        Ok(())
    }

    /// How much room each waiting text takes and whose it is, without reading any.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn waiting_sizes(&self, link: LinkNumber) -> Result<Vec<WaitingText>, StoreError> {
        self.read(|transaction| waiting_sizes(transaction, link))
    }

    /// Withdraws whatever waits from someone who may not be heard any more, which is what a stop
    /// between a change of trust and its withdrawal would leave.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn withdraw_untrusted(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        let mut heard: Vec<(AccountId, ChatId)> = self
            .read(|transaction| index(transaction, link))?
            .into_iter()
            .map(|entry| (entry.sender, entry.chat))
            .collect();
        heard.sort_unstable_by_key(|(sender, chat)| (*sender.bytes(), *chat));
        heard.dedup();
        let groups = self.groups(link)?;
        for (sender, chat) in heard {
            let is_contact = self.contact(link, sender)?.is_some();
            // A direct chat is the account it is with, also where the owner wrote.
            let with = AccountId::from_bytes(*chat.bytes());
            let group = groups.iter().find(|group| group.id.chat() == chat);
            let may_be_heard = match group {
                None => self.contact(link, with)?.is_some() && !self.is_suspended(ours, with)?,
                Some(group) => {
                    let is_member = !group.has_left && group.membership.has(sender);
                    is_member && (is_contact || !self.is_revoked(ours, sender)?)
                }
            };
            if !may_be_heard || self.is_suspended(ours, sender)? {
                self.withdraw_where(link, now, |entry| {
                    entry.sender == sender && entry.chat == chat
                })?;
            }
        }
        self.stop_untrusted_sends(link, ours)
    }
}
