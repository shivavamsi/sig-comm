//! Accepted sends and their parts, and the one result each send ends with.
//!
//! A part's key is the link's number, the send's ID and the part's number. The change that saves a
//! send's result removes all its parts, and with them their text.

use std::time::SystemTime;

use sig_comm_core::limits::{Collection, MAXIMUM_PARTS_PER_SEND};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::retry::is_expired;
use sig_comm_core::send_state::{
    AcceptedSend, FailureReason, PartState, SendId, SendPart, SendResult,
};
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::ApprovalId;

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader};
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const PARTS: Collection = Collection::OutgoingParts;
const RESULTS: Collection = Collection::Results;
const STATE: Collection = Collection::SendState;
const HOLD: &[u8] = b"hold";
const LAST_STAMP: &[u8] = b"stamp";
/// A part's record without its text, and its key.
const PART_OVERHEAD_BYTES: usize = 128;
/// A result's record and its key.
const RESULT_BYTES: usize = 64;

/// A send to be accepted.
#[derive(Debug, Clone, Copy)]
pub struct NewSend<'texts> {
    pub id: SendId,
    pub event: EventId,
    pub approval: ApprovalId,
    pub chat: AccountId,
    pub expires: SystemTime,
    /// One for each part, in order.
    pub texts: &'texts [TextMessage],
}

/// How an attempt on a part ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartOutcome {
    Accepted,
    /// Signal did not take it, and it may be tried again from this time.
    TryAgain(SystemTime),
    Refused(FailureReason),
    /// Signal may or may not have taken it.
    InDoubt,
}

/// Why no part is to be attempted at present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SendHold {
    /// The end of a wait that Signal asked for.
    pub until: Option<SystemTime>,
    /// The link for which Signal asks the operator to verify.
    pub challenged: Option<LinkNumber>,
}

fn part_key(link: LinkNumber, send: SendId, number: u16) -> Vec<u8> {
    link.key(&send.part_key(number))
}

/// The state and the event ID stand first, so that a send can be ended without reading the rest.
fn part_record(part: &SendPart) -> Vec<u8> {
    [
        &[part.state.code(), RECORD_VERSION],
        part.send.event.bytes().as_slice(),
        part.send.approval.bytes(),
        part.send.chat.bytes(),
        &milliseconds_since_1970(part.send.queued).to_be_bytes(),
        &milliseconds_since_1970(part.send.expires).to_be_bytes(),
        &part.send.total_parts.to_be_bytes(),
        &part.sent_milliseconds.to_be_bytes(),
        &part.attempts.to_be_bytes(),
        &milliseconds_since_1970(part.next_attempt).to_be_bytes(),
        part.text.as_str().as_bytes(),
    ]
    .concat()
}

pub(crate) fn state_and_event(value: &[u8]) -> Option<(PartState, EventId)> {
    let (&[state, version], rest) = value.split_first_chunk()?;
    let (event, _) = rest.split_first_chunk()?;
    (version == RECORD_VERSION).then_some(())?;
    Some((PartState::from_code(state)?, EventId::from_bytes(*event)))
}

fn part_from(link: LinkNumber, key: &[u8], value: &[u8]) -> Result<SendPart, StoreError> {
    let damaged = StoreError::Unavailable;
    let mut key = Reader(key.strip_prefix(link.key(&[]).as_slice()).ok_or(damaged)?);
    let id = SendId::from_bytes(key.take()?);
    let number = u16::from_be_bytes(key.take()?);
    let (state, event) = state_and_event(value).ok_or(damaged)?;
    let mut reader = Reader(value.get(2 + event.bytes().len()..).ok_or(damaged)?);
    let approval = ApprovalId::from_bytes(reader.take()?);
    let chat = AccountId::from_bytes(reader.take()?);
    let queued = reader.time()?;
    let expires = reader.time()?;
    let total_parts = u16::from_be_bytes(reader.take()?);
    let sent_milliseconds = u64::from_be_bytes(reader.take()?);
    let attempts = reader.number()?;
    let next_attempt = reader.time()?;
    let text = String::from_utf8(reader.0.to_vec())
        .ok()
        .and_then(TextMessage::new)
        .ok_or(damaged)?;
    Ok(SendPart {
        send: AcceptedSend {
            id,
            event,
            link,
            approval,
            chat,
            queued,
            expires,
            total_parts,
        },
        number,
        sent_milliseconds,
        state,
        attempts,
        next_attempt,
        text,
    })
}

/// The parts of the unfinished sends of `link` whose IDs start with `start`. Each send's parts are
/// together and in their order.
fn parts_under(
    transaction: &Transaction<'_>,
    link: LinkNumber,
    start: &[u8],
) -> Result<Vec<SendPart>, StoreError> {
    transaction
        .records_with_prefix(PARTS, &link.key(start))?
        .iter()
        .map(|(key, value)| part_from(link, key, value))
        .collect()
}

fn by_send(parts: &[SendPart]) -> impl Iterator<Item = &[SendPart]> {
    parts.chunk_by(|one, next| one.send.id == next.send.id)
}

fn is_at_signal(parts: &[SendPart]) -> bool {
    parts.iter().any(|part| part.state == PartState::Attempting)
}

pub(crate) fn save_result(
    transaction: &mut Transaction<'_>,
    send: &[u8],
    event: EventId,
    result: SendResult,
) -> Result<(), StoreError> {
    let record = [event.bytes().as_slice(), &result.to_bytes()].concat();
    transaction.put_record(RESULTS, send, &record)
}

/// Saves the result of the send whose parts these all are, and removes them.
fn finish(
    transaction: &mut Transaction<'_>,
    parts: &[SendPart],
    reason: FailureReason,
) -> Result<(), StoreError> {
    let Some(first) = parts.first() else {
        return Ok(());
    };
    let states: Vec<PartState> = parts.iter().map(|part| part.state).collect();
    let result = SendResult::ending(&states, reason);
    save_result(transaction, first.send.id.bytes(), first.send.event, result)?;
    parts.iter().try_for_each(|part| {
        let key = part_key(part.send.link, part.send.id, part.number);
        transaction.delete_record(PARTS, &key)
    })
}

/// Changes a waiting part, counting a try. False when the part is not waiting.
fn try_part(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    number: u16,
    change: impl FnOnce(&mut SendPart),
) -> Result<bool, StoreError> {
    let key = part_key(link, send, number);
    let Some(value) = transaction.record(PARTS, &key)? else {
        return Ok(false);
    };
    let mut part = part_from(link, &key, &value)?;
    if part.state != PartState::Waiting {
        return Ok(false);
    }
    part.attempts = part.attempts.saturating_add(1);
    change(&mut part);
    transaction.put_record(PARTS, &key, &part_record(&part))?;
    Ok(true)
}

fn settle(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    number: u16,
    outcome: PartOutcome,
) -> Result<bool, StoreError> {
    let mut parts = parts_under(transaction, link, send.bytes())?;
    let Some(part) = parts
        .iter_mut()
        .find(|part| part.number == number && part.state == PartState::Attempting)
    else {
        return Ok(false);
    };
    let reason = match outcome {
        PartOutcome::Accepted => {
            part.state = PartState::Accepted;
            None
        }
        PartOutcome::TryAgain(at) => {
            part.state = PartState::Waiting;
            part.next_attempt = at;
            None
        }
        PartOutcome::Refused(reason) => {
            part.state = PartState::Refused;
            Some(reason)
        }
        PartOutcome::InDoubt => {
            part.state = PartState::Uncertain;
            Some(FailureReason::Uncertain)
        }
    };
    let record = part_record(part);
    let is_over = reason.is_some() || parts.iter().all(|part| part.state == PartState::Accepted);
    if is_over {
        // The reason is not used when every part was accepted.
        finish(
            transaction,
            &parts,
            reason.unwrap_or(FailureReason::Uncertain),
        )?;
    } else {
        transaction.put_record(PARTS, &part_key(link, send, number), &record)?;
    }
    Ok(true)
}

impl LinkChange<'_, '_> {
    /// Marks the part as being with Signal, which is saved before anything is sent. False when the
    /// part is not waiting.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn hand_over(&mut self, send: SendId, number: u16) -> Result<bool, StoreError> {
        let outcome = try_part(self.transaction, self.link, send, number, |part| {
            part.state = PartState::Attempting;
        });
        self.noted(outcome)
    }

    /// Puts off a waiting part that could not be made ready, so that nothing was handed over. False
    /// when the part is not waiting.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn postpone(
        &mut self,
        send: SendId,
        number: u16,
        until: SystemTime,
    ) -> Result<bool, StoreError> {
        let outcome = try_part(self.transaction, self.link, send, number, |part| {
            part.next_attempt = until;
        });
        self.noted(outcome)
    }

    /// Records how the attempt on a part ended, with the send's result when that ends it. False when
    /// the part is not with Signal.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn settle(
        &mut self,
        send: SendId,
        number: u16,
        outcome: PartOutcome,
    ) -> Result<bool, StoreError> {
        let settled = settle(self.transaction, self.link, send, number, outcome);
        self.noted(settled)
    }
}

fn last_stamp(transaction: &Transaction<'_>) -> Result<u64, StoreError> {
    transaction
        .record(STATE, LAST_STAMP)?
        .map_or(Ok(0), |record| {
            Reader(&record).take().map(u64::from_be_bytes)
        })
}

fn hold_from(record: &[u8]) -> Result<SendHold, StoreError> {
    let mut reader = Reader(record);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let until = reader.time()?;
    let challenged = u64::from_be_bytes(reader.take()?);
    // Neither a wait that ends in 1970 nor link 0 exists, so 0 stands for none.
    Ok(SendHold {
        until: (until != SystemTime::UNIX_EPOCH).then_some(until),
        challenged: (challenged != 0).then(|| LinkNumber::saved(challenged)),
    })
}

impl Store {
    /// Accepts a send, with room for every part and for its result.
    ///
    /// # Errors
    /// Stores nothing when the queue or the results are full, the data budget is used up, or the
    /// send has no part or more than a send may have.
    pub fn queue_send(
        &mut self,
        link: LinkNumber,
        send: &NewSend<'_>,
        now: SystemTime,
    ) -> Result<(), StoreError> {
        let total_parts =
            u16::try_from(send.texts.len()).map_err(|_too_many| StoreError::TooLarge)?;
        if !(1..=MAXIMUM_PARTS_PER_SEND).contains(&total_parts) {
            return Err(StoreError::TooLarge);
        }
        self.write(Purpose::NewWork, |transaction| {
            let unfinished = by_send(&parts_under(transaction, link, &[])?).count();
            // Each unfinished send still needs room for its result.
            if transaction.count_records(RESULTS)? + unfinished >= RESULTS.limit() {
                return Err(StoreError::LimitReached(RESULTS));
            }
            // The copies for our other devices take room from the parts.
            let taken = transaction.count_records(PARTS)?
                + transaction.count_records(Collection::SyncCopies)?;
            if taken + send.texts.len() > PARTS.limit() {
                return Err(StoreError::LimitReached(PARTS));
            }
            let mut stamp = last_stamp(transaction)?;
            for (number, text) in (0..).zip(send.texts) {
                stamp = milliseconds_since_1970(now).max(stamp.saturating_add(1));
                let part = SendPart {
                    send: AcceptedSend {
                        id: send.id,
                        event: send.event,
                        link,
                        approval: send.approval,
                        chat: send.chat,
                        queued: now,
                        expires: send.expires,
                        total_parts,
                    },
                    number,
                    sent_milliseconds: stamp,
                    state: PartState::Waiting,
                    attempts: 0,
                    next_attempt: now,
                    text: text.clone(),
                };
                let key = part_key(link, send.id, number);
                transaction.put_record(PARTS, &key, &part_record(&part))?;
            }
            transaction.put_record(STATE, LAST_STAMP, &stamp.to_be_bytes())
        })
    }

    /// The parts of every send of `link` that has no result yet, in the order they were accepted.
    ///
    /// # Errors
    /// Fails when the data cannot be read or is not such a part.
    pub fn unfinished_parts(&self, link: LinkNumber) -> Result<Vec<SendPart>, StoreError> {
        let mut parts = self.read(|transaction| parts_under(transaction, link, &[]))?;
        parts.sort_by_key(|part| part.sent_milliseconds);
        Ok(parts)
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a result.
    pub fn send_result(&self, send: SendId) -> Result<Option<(EventId, SendResult)>, StoreError> {
        let Some(record) = self.read(|transaction| transaction.record(RESULTS, send.bytes()))?
        else {
            return Ok(None);
        };
        record
            .split_first_chunk()
            .and_then(|(event, result)| {
                Some((EventId::from_bytes(*event), SendResult::from_bytes(result)?))
            })
            .map(Some)
            .ok_or(StoreError::Unavailable)
    }

    /// Ends each unfinished send of `link` for which `reason` names one, in as few changes as hold
    /// them.
    fn end_where(
        &mut self,
        link: LinkNumber,
        reason: impl Fn(&[SendPart]) -> Option<FailureReason>,
    ) -> Result<(), StoreError> {
        let parts = self.read(|transaction| parts_under(transaction, link, &[]))?;
        if !by_send(&parts).any(|send| reason(send).is_some()) {
            return Ok(());
        }
        while !self.write(Purpose::Completion, |transaction| {
            let parts = parts_under(transaction, link, &[])?;
            for send in by_send(&parts) {
                let Some(reason) = reason(send) else {
                    continue;
                };
                let bytes = send
                    .iter()
                    .map(|part| PART_OVERHEAD_BYTES + part.text.as_str().len())
                    .sum::<usize>();
                if !transaction.has_room(send.len() + 1, bytes + RESULT_BYTES) {
                    return Ok(false);
                }
                finish(transaction, send, reason)?;
            }
            Ok(true)
        })? {}
        Ok(())
    }

    /// Takes each part that was with Signal when the answer could no longer arrive as in doubt,
    /// which ends its send.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn settle_interrupted(&mut self, link: LinkNumber) -> Result<(), StoreError> {
        self.lose_interrupted_copies(link)?;
        self.end_where(link, |send| {
            is_at_signal(send).then_some(FailureReason::Uncertain)
        })
    }

    /// Ends each send for which `reason` names one and that has no part with Signal. The others end
    /// with their answer.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn end_sends(
        &mut self,
        link: LinkNumber,
        reason: impl Fn(&AcceptedSend) -> Option<FailureReason>,
    ) -> Result<(), StoreError> {
        self.end_where(link, |parts| {
            let named = reason(&parts.first()?.send)?;
            (!is_at_signal(parts)).then_some(named)
        })
    }

    /// Ends the sends to `chat` that have no part with Signal. The others end with their answer.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn stop_chat_sends(
        &mut self,
        link: LinkNumber,
        chat: AccountId,
        reason: FailureReason,
    ) -> Result<(), StoreError> {
        self.end_sends(link, |send| (send.chat == chat).then_some(reason))
    }

    /// Ends the sends whose time is up and that have no part with Signal.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn expire_sends(&mut self, link: LinkNumber, now: SystemTime) -> Result<(), StoreError> {
        self.expire_copies(link, now)?;
        self.end_sends(link, |send| {
            is_expired(send.expires, now).then_some(FailureReason::Expired)
        })
    }

    /// Why nothing more may be sent under the approval the send was accepted for.
    fn distrust(
        &self,
        ours: AccountId,
        send: &AcceptedSend,
    ) -> Result<Option<FailureReason>, StoreError> {
        let approval = self
            .contact(send.link, send.chat)?
            .map(|contact| contact.approval);
        if approval != Some(send.approval) {
            return Ok(Some(FailureReason::AccessRemoved));
        }
        let is_suspended = self.is_suspended(ours, send.chat)?;
        Ok(is_suspended.then_some(FailureReason::IdentityChanged))
    }

    /// Ends what waits for anyone who is not a contact in good standing under the approval the send
    /// was accepted for.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub(crate) fn stop_untrusted_sends(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
    ) -> Result<(), StoreError> {
        let parts = self.read(|transaction| parts_under(transaction, link, &[]))?;
        let mut stopped = Vec::new();
        for first in by_send(&parts).filter_map(<[SendPart]>::first) {
            if let Some(reason) = self.distrust(ours, &first.send)? {
                stopped.push((first.send.id, reason));
            }
        }
        self.end_sends(link, |send| {
            let found = stopped.iter().find(|(id, _)| *id == send.id);
            found.map(|&(_, reason)| reason)
        })
    }

    /// # Errors
    /// Fails when the data cannot be read or is not a hold.
    pub fn send_hold(&self) -> Result<SendHold, StoreError> {
        self.read(|transaction| transaction.record(STATE, HOLD))?
            .map_or(Ok(SendHold::default()), |record| hold_from(&record))
    }

    /// # Errors
    /// Fails when the data cannot be written.
    pub fn save_send_hold(&mut self, hold: SendHold) -> Result<(), StoreError> {
        let until = hold.until.map_or(0, milliseconds_since_1970);
        let challenged = hold.challenged.map_or(0, LinkNumber::value);
        let record = [
            &[RECORD_VERSION],
            until.to_be_bytes().as_slice(),
            &challenged.to_be_bytes(),
        ]
        .concat();
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(STATE, HOLD, &record)
        })
    }
}
