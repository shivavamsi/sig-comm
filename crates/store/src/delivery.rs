//! What is owed to apps: the messages that wait and the results of what they sent. Each stays until
//! its app takes it over, and then only its ID is kept, so that saying so again does no harm.

use std::time::SystemTime;

use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::{ClientId, ScopeId};
use sig_comm_core::limits::{ACKNOWLEDGED_WINDOW, Collection};
use sig_comm_core::link::LinkNumber;
use sig_comm_core::send_state::{Quoted, SendId, SendResult};
use sig_comm_core::text_message::{EventId, IncomingEvent};

use crate::account::milliseconds_since_1970;
use crate::incoming::{event_from, event_key, index};
use crate::protocol::Reader;
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const RESULTS: Collection = Collection::AppResults;
const SENDS: Collection = Collection::Results;
/// Acknowledged IDs, and the same again by when, so that the oldest can be let go.
const TAKEN: Collection = Collection::AcknowledgedIds;
const ORDER: Collection = Collection::AcknowledgedOrder;
/// More than are added at once, so that what has grown too old is cleared as fast as it ages.
const CLEARED_AT_ONCE: usize = 4;
/// Each takes two changes, of which one transaction holds 100.
const DISCARDED_AT_ONCE: usize = 40;
const TIME_BYTES: usize = 8;

/// The result of a send, for the app that made it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppResult {
    pub event: EventId,
    pub send: SendId,
    pub scope: ScopeId,
    pub chat: ChatId,
    pub client_id: ClientId,
    pub result: SendResult,
}

/// Whose a connection is: one app's, or one chat of it.
#[derive(Debug, Clone, Copy)]
pub struct Owner<'a> {
    pub scope: &'a ScopeId,
    /// The assignments whose messages it may have.
    pub assignments: &'a [AssignmentId],
    /// Set for a connection of one chat.
    pub chat: Option<ChatId>,
}

impl Owner<'_> {
    fn may_have_result(&self, result: &AppResult) -> bool {
        result.scope == *self.scope && self.chat.is_none_or(|chat| chat == result.chat)
    }
}

/// What one owed item is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owed {
    Message(IncomingEvent),
    Result(AppResult),
}

fn damaged<Cause>(_cause: Cause) -> StoreError {
    StoreError::Unavailable
}

/// Each text is written as its length, in one byte, and itself.
pub(crate) fn push_text(record: &mut Vec<u8>, text: &str) -> Result<(), StoreError> {
    record.push(u8::try_from(text.len()).map_err(damaged)?);
    record.extend(text.as_bytes());
    Ok(())
}

pub(crate) fn take_text(reader: &mut Reader<'_>) -> Result<String, StoreError> {
    let [length] = reader.take()?;
    let (text, rest) = reader
        .0
        .split_at_checked(usize::from(length))
        .ok_or(StoreError::Unavailable)?;
    reader.0 = rest;
    String::from_utf8(text.to_vec()).map_err(damaged)
}

fn result_record(result: &AppResult) -> Result<Vec<u8>, StoreError> {
    let mut record = vec![RECORD_VERSION];
    record.extend(result.event.bytes());
    record.extend(result.send.bytes());
    record.extend(result.chat.bytes());
    push_text(&mut record, result.scope.as_str())?;
    push_text(&mut record, result.client_id.as_str())?;
    record.extend(result.result.to_bytes());
    Ok(record)
}

pub(crate) fn result_from(value: &[u8]) -> Result<AppResult, StoreError> {
    let mut reader = Reader(value);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let event = EventId::from_bytes(reader.take()?);
    let send = SendId::from_bytes(reader.take()?);
    let chat = ChatId::from_bytes(reader.take()?);
    let scope = ScopeId::parse(&take_text(&mut reader)?).ok_or(StoreError::Unavailable)?;
    let client_id = ClientId::parse(&take_text(&mut reader)?).ok_or(StoreError::Unavailable)?;
    let result = SendResult::from_bytes(reader.0).ok_or(StoreError::Unavailable)?;
    Ok(AppResult {
        event,
        send,
        scope,
        chat,
        client_id,
        result,
    })
}

/// Every result that waits for an app, each with its place in the order of saving.
fn results(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<(u64, AppResult)>, StoreError> {
    transaction
        .records_with_prefix(RESULTS, &link.key(&[]))?
        .into_iter()
        .map(|(key, value)| {
            let place = key.last_chunk().ok_or(StoreError::Unavailable)?;
            Ok((u64::from_be_bytes(*place), result_from(&value)?))
        })
        .collect()
}

/// Whose each waiting result is.
pub(crate) fn result_scopes(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<ScopeId>, StoreError> {
    let waiting = results(transaction, link)?;
    Ok(waiting
        .into_iter()
        .map(|(_, result)| result.scope)
        .collect())
}

/// The last place any result has, so that whatever is saved next comes after it.
pub(crate) fn last_result_place(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Option<u64>, StoreError> {
    let places = results(transaction, link)?;
    Ok(places.into_iter().map(|(place, _)| place).max())
}

fn order_key(link: LinkNumber, when: &[u8], event: &[u8]) -> Vec<u8> {
    link.key(&[when, event].concat())
}

/// Removes the ID that an entry of the order stands for.
fn forget(transaction: &mut Transaction<'_>, entry: &[u8]) -> Result<(), StoreError> {
    let (link, rest) = entry
        .split_first_chunk::<8>()
        .ok_or(StoreError::Unavailable)?;
    let event = rest.get(TIME_BYTES..).ok_or(StoreError::Unavailable)?;
    transaction.delete_record(TAKEN, &[link.as_slice(), event].concat())?;
    transaction.delete_record(ORDER, entry)
}

/// Whether the owner took this event over lately enough to be believed when it says so again.
fn was_taken(
    transaction: &Transaction<'_>,
    link: LinkNumber,
    owner: &Owner<'_>,
    event: EventId,
    now: SystemTime,
) -> Result<bool, StoreError> {
    let Some(value) = transaction.record(TAKEN, &link.key(event.bytes()))? else {
        return Ok(false);
    };
    let mut reader = Reader(&value);
    let when = reader.time()?;
    let chat = ChatId::from_bytes(reader.take()?);
    let scope = take_text(&mut reader)?;
    // A clock set back makes it look new, which only lets the same app repeat itself.
    let is_recent = now
        .duration_since(when)
        .map_or(true, |age| age < ACKNOWLEDGED_WINDOW);
    Ok(is_recent && scope == owner.scope.as_str() && owner.chat.is_none_or(|own| own == chat))
}

/// Keeps the ID and whose it was, and nothing of what it was.
pub(crate) fn remember(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    owner: &Owner<'_>,
    chat: ChatId,
    event: EventId,
    now: SystemTime,
) -> Result<(), StoreError> {
    if let Some(cutoff) = now.checked_sub(ACKNOWLEDGED_WINDOW) {
        let bound = link.key(&(milliseconds_since_1970(cutoff) + 1).to_be_bytes());
        for (entry, _) in transaction.records_below(ORDER, &bound, CLEARED_AT_ONCE)? {
            forget(transaction, &entry)?;
        }
    }
    if transaction.count_records(TAKEN)? >= TAKEN.limit() {
        for (entry, _) in transaction.records_below(ORDER, &link.key(&[0xff; 24]), 1)? {
            forget(transaction, &entry)?;
        }
    }
    let when = milliseconds_since_1970(now).to_be_bytes();
    let mut record = when.to_vec();
    record.extend(chat.bytes());
    push_text(&mut record, owner.scope.as_str())?;
    transaction.put_record(TAKEN, &link.key(event.bytes()), &record)?;
    transaction.put_record(ORDER, &order_key(link, &when, event.bytes()), &[])
}

/// Removes what `event` stands for, if it is the owner's, and says of which chat it was.
fn take_over(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    owner: &Owner<'_>,
    event: EventId,
) -> Result<Option<ChatId>, StoreError> {
    let message = index(transaction, link)?.into_iter().find(|entry| {
        entry.event == Some(event)
            && entry
                .assignment
                .is_some_and(|id| owner.assignments.contains(&id))
            && owner.chat.is_none_or(|chat| chat == entry.chat)
    });
    if let Some(entry) = message {
        entry.remove(transaction, link)?;
        return Ok(Some(entry.chat));
    }
    let result = results(transaction, link)?
        .into_iter()
        .find(|(_, result)| result.event == event && owner.may_have_result(result));
    let Some((place, result)) = result else {
        return Ok(None);
    };
    transaction.delete_record(RESULTS, &link.key(&place.to_be_bytes()))?;
    transaction.delete_record(SENDS, result.send.bytes())?;
    Ok(Some(result.chat))
}

/// Keeps a result for its app, after all that was saved before it.
pub(crate) fn save_app_result(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    result: &AppResult,
) -> Result<(), StoreError> {
    let message = index(transaction, link)?
        .into_iter()
        .map(|entry| entry.sequence)
        .max();
    let last = message.max(last_result_place(transaction, link)?);
    let place = last.map_or(1, |last| last.saturating_add(1));
    let key = link.key(&place.to_be_bytes());
    transaction.put_record(RESULTS, &key, &result_record(result)?)
}

impl Store {
    /// Removes the results of every app whose scope is none of `scopes`, as none can take them
    /// over any more.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving some.
    pub fn discard_results_outside(
        &mut self,
        link: LinkNumber,
        scopes: &[ScopeId],
    ) -> Result<(), StoreError> {
        let outside: Vec<(u64, AppResult)> = self
            .read(|transaction| results(transaction, link))?
            .into_iter()
            .filter(|(_, result)| !scopes.contains(&result.scope))
            .collect();
        for chunk in outside.chunks(DISCARDED_AT_ONCE) {
            self.write(Purpose::Completion, |transaction| {
                for (place, result) in chunk {
                    transaction.delete_record(RESULTS, &link.key(&place.to_be_bytes()))?;
                    transaction.delete_record(SENDS, result.send.bytes())?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// The scope and chat of each result that its app has not taken over.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn waiting_results(&self, link: LinkNumber) -> Result<Vec<(ScopeId, ChatId)>, StoreError> {
        let waiting = self.read(|transaction| results(transaction, link))?;
        Ok(waiting
            .into_iter()
            .map(|(_, result)| (result.scope, result.chat))
            .collect())
    }

    /// The IDs of all that is owed to `owner`, in the order it was saved. No text is read.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn owed(&self, link: LinkNumber, owner: &Owner<'_>) -> Result<Vec<EventId>, StoreError> {
        self.read(|transaction| {
            let messages = index(transaction, link)?.into_iter().filter_map(|entry| {
                let is_owners = entry
                    .assignment
                    .is_some_and(|id| owner.assignments.contains(&id))
                    && owner.chat.is_none_or(|chat| chat == entry.chat);
                Some((entry.sequence, entry.event.filter(|_| is_owners)?))
            });
            let mut owed: Vec<(u64, EventId)> = messages.collect();
            owed.extend(
                results(transaction, link)?
                    .into_iter()
                    .filter(|(_, result)| owner.may_have_result(result))
                    .map(|(place, result)| (place, result.event)),
            );
            owed.sort_unstable_by_key(|&(place, _)| place);
            Ok(owed.into_iter().map(|(_, event)| event).collect())
        })
    }

    /// The chat of each message that is owed to `owner`. No text is read.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn owed_chats(
        &self,
        link: LinkNumber,
        owner: &Owner<'_>,
    ) -> Result<Vec<(EventId, ChatId)>, StoreError> {
        self.read(|transaction| {
            let entries = index(transaction, link)?.into_iter().filter(|entry| {
                entry
                    .assignment
                    .is_some_and(|id| owner.assignments.contains(&id))
                    && owner.chat.is_none_or(|chat| chat == entry.chat)
            });
            Ok(entries
                .filter_map(|entry| Some((entry.event?, entry.chat)))
                .collect())
        })
    }

    /// The one item with `event`, if it is still owed to `owner`.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not such an item.
    pub fn owed_item(
        &self,
        link: LinkNumber,
        owner: &Owner<'_>,
        event: EventId,
    ) -> Result<Option<Owed>, StoreError> {
        self.read(|transaction| {
            let message = index(transaction, link)?.into_iter().find(|entry| {
                entry.event == Some(event)
                    && entry
                        .assignment
                        .is_some_and(|id| owner.assignments.contains(&id))
                    && owner.chat.is_none_or(|chat| chat == entry.chat)
            });
            if let Some(entry) = message {
                let key = event_key(link, entry.sequence);
                let value = transaction.record(Collection::IncomingMessages, &key)?;
                return value
                    .map(|value| {
                        let mut message = event_from(&value)?;
                        message.id = event;
                        message.assignment = entry.assignment;
                        Ok(Owed::Message(message))
                    })
                    .transpose();
            }
            let result = results(transaction, link)?
                .into_iter()
                .map(|(_, result)| result)
                .find(|result| result.event == event && owner.may_have_result(result));
            Ok(result.map(Owed::Result))
        })
    }

    /// What a send may quote of the message `event`: it waits in `chat` for this owner, says when
    /// it was sent, and no other waiting message of the chat says the same.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not such a message.
    pub fn quotable(
        &self,
        link: LinkNumber,
        owner: &Owner<'_>,
        chat: ChatId,
        event: EventId,
    ) -> Result<Option<Quoted>, StoreError> {
        self.read(|transaction| {
            let mut quoted = None;
            let mut others = Vec::new();
            for entry in index(transaction, link)? {
                if entry.chat != chat {
                    continue;
                }
                let key = event_key(link, entry.sequence);
                let Some(value) = transaction.record(Collection::IncomingMessages, &key)? else {
                    continue;
                };
                let sent_at = event_from(&value)?.sent_at;
                let is_owners = entry
                    .assignment
                    .is_some_and(|id| owner.assignments.contains(&id));
                if entry.event == Some(event) && is_owners {
                    quoted = Some((entry.sequence, sent_at, entry.sender));
                } else {
                    others.push((entry.sequence, sent_at));
                }
            }
            Ok(quoted
                .filter(|&(sequence, time, _)| {
                    !others
                        .iter()
                        .any(|&(other, sent)| other != sequence && sent == time)
                })
                .and_then(|(_, time, author)| {
                    time.map(|sent_at| Quoted {
                        author,
                        sent_milliseconds: milliseconds_since_1970(sent_at),
                    })
                }))
        })
    }

    /// Takes over `event` for good: its content goes and its ID stays, in one change. Says false
    /// of an event that is not the owner's, or that is no longer remembered.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving the event owed.
    pub fn acknowledge(
        &mut self,
        link: LinkNumber,
        owner: &Owner<'_>,
        event: EventId,
        now: SystemTime,
    ) -> Result<bool, StoreError> {
        if self.read(|transaction| was_taken(transaction, link, owner, event, now))? {
            return Ok(true);
        }
        // It frees room, so it must go through when there is none.
        self.write(Purpose::Completion, |transaction| {
            let Some(chat) = take_over(transaction, link, owner, event)? else {
                return Ok(false);
            };
            remember(transaction, link, owner, chat, event, now)?;
            Ok(true)
        })
    }

    /// Keeps the result of a send for the app that made it.
    ///
    /// # Errors
    /// Fails when there is no room or the data cannot be written.
    pub fn save_app_result(
        &mut self,
        link: LinkNumber,
        result: &AppResult,
    ) -> Result<(), StoreError> {
        self.write(Purpose::Completion, |transaction| {
            save_app_result(transaction, link, result)
        })
    }
}
