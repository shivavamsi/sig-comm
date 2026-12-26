//! Accepted sends and their parts, and the one result each send ends with.
//!
//! A part's key is the link's number, the send's ID and the part's number. The change that saves a
//! send's result removes all its parts, and with them their text.

use std::time::SystemTime;

use sig_comm_core::chat_id::ChatId;
use sig_comm_core::formatting::{Part, Style, StyleRange};
use sig_comm_core::group_result::{member_counts, part_state};
use sig_comm_core::limits::{Collection, MAXIMUM_PARTS_PER_SEND};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::rate_limit::counted;
use sig_comm_core::retry::is_expired;
use sig_comm_core::send_state::{
    AcceptedSend, FailureReason, MemberAttempt, PartState, SendId, SendPart, SendResult,
};
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_core::withdrawal::Withdrawn;

use crate::account::milliseconds_since_1970;
use crate::protocol::{LinkChange, Reader};
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const PARTS: Collection = Collection::OutgoingParts;
const RESULTS: Collection = Collection::Results;
const STATE: Collection = Collection::SendState;
const HOLD: &[u8] = b"hold";
const LAST_STAMP: &[u8] = b"stamp";
const ATTEMPTS: &[u8] = b"attempts";
/// The version of a part's record that holds styles before the text.
const STYLED_PART_VERSION: u8 = 2;
/// The version of a part to a group, which holds its members too.
const GROUP_PART_VERSION: u8 = 3;
/// An account and how far a part got with it.
const MEMBER_BYTES: usize = 17;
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
    pub chat: ChatId,
    pub expires: SystemTime,
    /// The parts, in order.
    pub parts: &'texts [Part],
    /// Those a send to a group goes to. Empty for a direct chat.
    pub members: &'texts [AccountId],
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
    /// Set while the operator has allowed one attempt in spite of that.
    pub is_attempt_allowed: bool,
}

fn part_key(link: LinkNumber, send: SendId, number: u16) -> Vec<u8> {
    link.key(&send.part_key(number))
}

/// The state and the event ID stand first, so that a send can be ended without reading the rest.
/// A part without styles is saved as before there were any.
fn part_record(part: &SendPart) -> Vec<u8> {
    let version = if !part.members.is_empty() {
        GROUP_PART_VERSION
    } else if !part.styles.is_empty() {
        STYLED_PART_VERSION
    } else {
        RECORD_VERSION
    };
    let mut details = Vec::new();
    if version != RECORD_VERSION {
        // A part of 2,048 bytes holds far fewer than 65,536.
        let count = u16::try_from(part.styles.len()).unwrap_or(u16::MAX);
        details.extend(count.to_be_bytes());
        for range in part.styles.iter().take(usize::from(count)) {
            details.push(range.style.code());
            details.extend(range.start.to_be_bytes());
            details.extend(range.length.to_be_bytes());
        }
    }
    if version == GROUP_PART_VERSION {
        let count = u16::try_from(part.members.len()).unwrap_or(u16::MAX);
        details.extend(count.to_be_bytes());
        for member in part.members.iter().take(usize::from(count)) {
            details.extend(member.account.bytes());
            details.push(member.state.code());
        }
    }
    [
        &[part.state.code(), version],
        part.send.event.bytes().as_slice(),
        part.send.approval.bytes(),
        part.send.chat.bytes(),
        &milliseconds_since_1970(part.send.queued).to_be_bytes(),
        &milliseconds_since_1970(part.send.expires).to_be_bytes(),
        &part.send.total_parts.to_be_bytes(),
        &part.sent_milliseconds.to_be_bytes(),
        &part.attempts.to_be_bytes(),
        &milliseconds_since_1970(part.next_attempt).to_be_bytes(),
        &details,
        part.text.as_str().as_bytes(),
    ]
    .concat()
}

pub(crate) fn state_and_event(value: &[u8]) -> Option<(PartState, EventId)> {
    let (&[state, version], rest) = value.split_first_chunk()?;
    let (event, _) = rest.split_first_chunk()?;
    matches!(
        version,
        RECORD_VERSION | STYLED_PART_VERSION | GROUP_PART_VERSION
    )
    .then_some(())?;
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
    let chat = ChatId::from_bytes(reader.take()?);
    let queued = reader.time()?;
    let expires = reader.time()?;
    let total_parts = u16::from_be_bytes(reader.take()?);
    let sent_milliseconds = u64::from_be_bytes(reader.take()?);
    let attempts = reader.number()?;
    let next_attempt = reader.time()?;
    let version = value.get(1).copied().ok_or(damaged)?;
    let mut styles = Vec::new();
    if version != RECORD_VERSION {
        for _ in 0..u16::from_be_bytes(reader.take()?) {
            let [code] = reader.take()?;
            styles.push(StyleRange {
                style: Style::from_code(code).ok_or(damaged)?,
                start: u32::from_be_bytes(reader.take()?),
                length: u32::from_be_bytes(reader.take()?),
            });
        }
    }
    let mut members = Vec::new();
    if version == GROUP_PART_VERSION {
        for _ in 0..u16::from_be_bytes(reader.take()?) {
            let account = AccountId::from_bytes(reader.take()?);
            let [code] = reader.take()?;
            let state = PartState::from_code(code).ok_or(damaged)?;
            members.push(MemberAttempt { account, state });
        }
    }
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
        styles,
        members,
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
    let mut result = SendResult::ending(&states, reason);
    if !first.members.is_empty() {
        let members: Vec<&[MemberAttempt]> =
            parts.iter().map(|part| part.members.as_slice()).collect();
        result.members = Some(member_counts(&members));
    }
    save_result(transaction, first.send.id.bytes(), first.send.event, result)?;
    parts.iter().try_for_each(|part| {
        let key = part_key(part.send.link, part.send.id, part.number);
        transaction.delete_record(PARTS, &key)
    })
}

/// Changes a waiting part. False when it is not waiting, or `change` finds nothing to change.
fn change_part(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    number: u16,
    change: impl FnOnce(&mut SendPart) -> bool,
) -> Result<bool, StoreError> {
    let key = part_key(link, send, number);
    let Some(value) = transaction.record(PARTS, &key)? else {
        return Ok(false);
    };
    let mut part = part_from(link, &key, &value)?;
    if part.state != PartState::Waiting || !change(&mut part) {
        return Ok(false);
    }
    transaction.put_record(PARTS, &key, &part_record(&part))?;
    Ok(true)
}

/// Changes a waiting part, counting a try. False when the part is not waiting.
fn try_part(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    number: u16,
    change: impl FnOnce(&mut SendPart),
) -> Result<bool, StoreError> {
    change_part(transaction, link, send, number, |part| {
        part.attempts = part.attempts.saturating_add(1);
        change(part);
        true
    })
}

/// Saves what changed about the part `number` of the send whose parts these all are. A part to a
/// group gets as far as its members did. The send ends when `reason` or its parts say so.
fn conclude(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    mut parts: Vec<SendPart>,
    number: u16,
    mut reason: Option<FailureReason>,
) -> Result<(), StoreError> {
    let is_partly_accepted = parts.iter().any(|part| {
        part.members
            .iter()
            .any(|member| member.state == PartState::Accepted)
    });
    let Some(part) = parts.iter_mut().find(|part| part.number == number) else {
        return Ok(());
    };
    if !part.members.is_empty() {
        part.state = part_state(&part.members);
        reason = match part.state {
            PartState::Uncertain => Some(FailureReason::Uncertain),
            PartState::Refused if is_partly_accepted => Some(FailureReason::PartlyAccepted),
            PartState::Refused => Some(reason.unwrap_or(FailureReason::AccessRemoved)),
            _ => None,
        };
    }
    let record = part_record(part);
    let is_over = reason.is_some() || parts.iter().all(|part| part.state == PartState::Accepted);
    if is_over {
        // The reason is not used when every part was accepted.
        finish(
            transaction,
            &parts,
            reason.unwrap_or(FailureReason::Uncertain),
        )
    } else {
        let send = parts.first().map(|part| part.send.id);
        send.map_or(Ok(()), |send| {
            transaction.put_record(PARTS, &part_key(link, send, number), &record)
        })
    }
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
    let (state, reason) = match outcome {
        PartOutcome::Accepted => (PartState::Accepted, None),
        PartOutcome::TryAgain(at) => {
            part.next_attempt = at;
            (PartState::Waiting, None)
        }
        PartOutcome::Refused(reason) => (PartState::Refused, Some(reason)),
        PartOutcome::InDoubt => (PartState::Uncertain, Some(FailureReason::Uncertain)),
    };
    part.state = state;
    // Of a part to a group, the answer is about the one member it was with.
    if let Some(member) = part
        .members
        .iter_mut()
        .find(|member| member.state == PartState::Attempting)
    {
        member.state = state;
    }
    conclude(transaction, link, parts, number, reason)?;
    Ok(true)
}

/// Changes members of a waiting part to a group, which may end the send.
fn change_members(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    number: u16,
    reason: Option<FailureReason>,
    change: impl Fn(&mut MemberAttempt),
) -> Result<(), StoreError> {
    let mut parts = parts_under(transaction, link, send.bytes())?;
    let Some(part) = parts
        .iter_mut()
        .find(|part| part.number == number && part.state == PartState::Waiting)
    else {
        return Ok(());
    };
    part.members.iter_mut().for_each(change);
    conclude(transaction, link, parts, number, reason)
}

impl LinkChange<'_, '_> {
    /// Counts an attempt made at `now`, and forgets those that no longer count.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn note_attempt(&mut self, now: SystemTime) -> Result<(), StoreError> {
        let noted = saved_attempts(self.transaction).and_then(|saved| {
            let mut record = vec![RECORD_VERSION];
            for at in counted(&saved, now).into_iter().chain([now]) {
                record.extend(milliseconds_since_1970(at).to_be_bytes());
            }
            self.transaction.put_record(STATE, ATTEMPTS, &record)
        });
        self.noted(noted)
    }

    /// Uses up the one attempt the operator allowed, when there is one.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn spend_allowed_attempt(&mut self) -> Result<(), StoreError> {
        let spent = self.transaction.record(STATE, HOLD).and_then(|record| {
            let Some(record) = record else {
                return Ok(());
            };
            let mut hold = hold_from(&record)?;
            if !hold.is_attempt_allowed {
                return Ok(());
            }
            hold.is_attempt_allowed = false;
            self.transaction.put_record(STATE, HOLD, &hold_record(hold))
        });
        self.noted(spent)
    }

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

    /// Marks one member's turn at a part to a group as being with Signal, which is saved before
    /// anything is sent. The first member of an attempt counts it. False when the part or the
    /// member is not waiting.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn hand_over_member(
        &mut self,
        send: SendId,
        number: u16,
        account: AccountId,
        is_new_attempt: bool,
    ) -> Result<bool, StoreError> {
        let outcome = change_part(self.transaction, self.link, send, number, |part| {
            let waiting = part
                .members
                .iter_mut()
                .find(|member| member.account == account && member.state == PartState::Waiting);
            let Some(member) = waiting else {
                return false;
            };
            member.state = PartState::Attempting;
            part.state = PartState::Attempting;
            part.attempts = part.attempts.saturating_add(u32::from(is_new_attempt));
            true
        });
        self.noted(outcome)
    }

    /// Leaves out the members who `may_receive` no longer covers and who have not had their turn
    /// at this part.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn skip_members(
        &mut self,
        send: SendId,
        number: u16,
        may_receive: impl Fn(AccountId) -> bool,
    ) -> Result<(), StoreError> {
        let outcome = change_members(self.transaction, self.link, send, number, None, |member| {
            if member.state == PartState::Waiting && !may_receive(member.account) {
                member.state = PartState::Skipped;
            }
        });
        self.noted(outcome)
    }

    /// Takes a member whose turn has not come as one Signal does not take the part for.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn refuse_member(
        &mut self,
        send: SendId,
        number: u16,
        account: AccountId,
        reason: FailureReason,
    ) -> Result<(), StoreError> {
        let outcome = change_members(
            self.transaction,
            self.link,
            send,
            number,
            Some(reason),
            |member| {
                if member.account == account && member.state == PartState::Waiting {
                    member.state = PartState::Refused;
                }
            },
        );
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
    // A hold saved before attempts could be allowed ends here.
    let is_attempt_allowed = !reader.0.is_empty() && reader.take::<1>()? == [1];
    // Neither a wait that ends in 1970 nor link 0 exists, so 0 stands for none.
    Ok(SendHold {
        until: (until != SystemTime::UNIX_EPOCH).then_some(until),
        challenged: (challenged != 0).then(|| LinkNumber::saved(challenged)),
        is_attempt_allowed,
    })
}

/// How many sends have no result yet.
pub(crate) fn unfinished_sends(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<usize, StoreError> {
    Ok(by_send(&parts_under(transaction, link, &[])?).count())
}

fn hold_record(hold: SendHold) -> Vec<u8> {
    let until = hold.until.map_or(0, milliseconds_since_1970);
    let challenged = hold.challenged.map_or(0, LinkNumber::value);
    [
        &[RECORD_VERSION],
        until.to_be_bytes().as_slice(),
        &challenged.to_be_bytes(),
        &[u8::from(hold.is_attempt_allowed)],
    ]
    .concat()
}

/// The parts of a new send, which wait to be handed over.
pub(crate) fn queue(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: &NewSend<'_>,
    now: SystemTime,
) -> Result<(), StoreError> {
    let total_parts = u16::try_from(send.parts.len()).map_err(|_too_many| StoreError::TooLarge)?;
    if !(1..=MAXIMUM_PARTS_PER_SEND).contains(&total_parts) {
        return Err(StoreError::TooLarge);
    }
    // Each unfinished send still needs room for its result.
    if transaction.count_records(RESULTS)? + unfinished_sends(transaction, link)? >= RESULTS.limit()
    {
        return Err(StoreError::LimitReached(RESULTS));
    }
    // The copies for our other devices take room from the parts.
    let taken =
        transaction.count_records(PARTS)? + transaction.count_records(Collection::SyncCopies)?;
    if taken + send.parts.len() > PARTS.limit() {
        return Err(StoreError::LimitReached(PARTS));
    }
    let mut stamp = last_stamp(transaction)?;
    for (number, wanted) in (0..).zip(send.parts) {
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
            text: wanted.text.clone(),
            styles: wanted.styles.clone(),
            members: send
                .members
                .iter()
                .map(|&account| MemberAttempt {
                    account,
                    state: PartState::Waiting,
                })
                .collect(),
        };
        let key = part_key(link, send.id, number);
        transaction.put_record(PARTS, &key, &part_record(&part))?;
    }
    transaction.put_record(STATE, LAST_STAMP, &stamp.to_be_bytes())
}

fn attempts_from(record: &[u8]) -> Result<Vec<SystemTime>, StoreError> {
    let mut reader = Reader(record);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let mut attempts = Vec::new();
    while !reader.0.is_empty() {
        attempts.push(reader.time()?);
    }
    Ok(attempts)
}

fn saved_attempts(transaction: &Transaction<'_>) -> Result<Vec<SystemTime>, StoreError> {
    transaction
        .record(STATE, ATTEMPTS)?
        .map_or(Ok(Vec::new()), |record| attempts_from(&record))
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
        self.write(Purpose::NewWork, |transaction| {
            queue(transaction, link, send, now)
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
    ) -> Result<u64, StoreError> {
        let parts = self.read(|transaction| parts_under(transaction, link, &[]))?;
        if !by_send(&parts).any(|send| reason(send).is_some()) {
            return Ok(0);
        }
        let mut ended = 0;
        while !self.write(Purpose::Completion, |transaction| {
            let parts = parts_under(transaction, link, &[])?;
            for send in by_send(&parts) {
                let Some(reason) = reason(send) else {
                    continue;
                };
                let bytes = send
                    .iter()
                    .map(|part| {
                        PART_OVERHEAD_BYTES
                            + part.text.as_str().len()
                            + part.members.len() * MEMBER_BYTES
                    })
                    .sum::<usize>();
                if !transaction.has_room(send.len() + 1, bytes + RESULT_BYTES) {
                    return Ok(false);
                }
                finish(transaction, send, reason)?;
                ended += 1;
            }
            Ok(true)
        })? {}
        Ok(ended)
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
        })?;
        Ok(())
    }

    /// Ends each of `sends` that is still unfinished: as uncertain when a part is with Signal,
    /// and otherwise for `reason`.
    pub(crate) fn end_unanswered(
        &mut self,
        link: LinkNumber,
        sends: &[SendId],
        reason: FailureReason,
    ) -> Result<(), StoreError> {
        self.end_where(link, |parts| {
            sends.contains(&parts.first()?.send.id).then(|| {
                if is_at_signal(parts) {
                    FailureReason::Uncertain
                } else {
                    reason
                }
            })
        })?;
        Ok(())
    }

    /// Ends each send for which `reason` names one and that has no part with Signal. The others end
    /// with their answer, and are reported as awaited.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn end_sends(
        &mut self,
        link: LinkNumber,
        reason: impl Fn(&AcceptedSend) -> Option<FailureReason>,
    ) -> Result<Withdrawn, StoreError> {
        let parts = self.read(|transaction| parts_under(transaction, link, &[]))?;
        let awaited = by_send(&parts)
            .filter(|parts| is_at_signal(parts))
            .filter_map(<[SendPart]>::first)
            .filter(|first| reason(&first.send).is_some())
            .map(|first| first.send.id)
            .collect();
        let stopped_sends = self.end_where(link, |parts| {
            let named = reason(&parts.first()?.send)?;
            (!is_at_signal(parts)).then_some(named)
        })?;
        Ok(Withdrawn {
            discarded_messages: 0,
            stopped_sends,
            awaited,
        })
    }

    /// Ends the sends to `chat` that have no part with Signal. The others end with their answer.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn stop_chat_sends(
        &mut self,
        link: LinkNumber,
        chat: ChatId,
        reason: FailureReason,
    ) -> Result<Withdrawn, StoreError> {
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
        })?;
        Ok(())
    }

    /// Why nothing more may be sent under the approval the send was accepted for.
    fn distrust(
        &self,
        ours: AccountId,
        send: &AcceptedSend,
    ) -> Result<Option<FailureReason>, StoreError> {
        let groups = self.groups(send.link)?;
        if let Some(group) = groups.iter().find(|group| group.id.chat() == send.chat) {
            return Ok(if group.approval != send.approval || group.has_left {
                Some(FailureReason::AccessRemoved)
            } else if self.has_suspended_member(ours, group)? {
                Some(FailureReason::IdentityChanged)
            } else {
                group
                    .audience
                    .is_paused
                    .then_some(FailureReason::AudienceChanged)
            });
        }
        let approval = self
            .contact(send.link, send.chat.contact())?
            .map(|contact| contact.approval);
        if approval != Some(send.approval) {
            return Ok(Some(FailureReason::AccessRemoved));
        }
        let is_suspended = self.is_suspended(ours, send.chat.contact())?;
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
        })?;
        Ok(())
    }

    /// When the recent part attempts were made.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn send_attempts(&self) -> Result<Vec<SystemTime>, StoreError> {
        self.read(saved_attempts)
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
        self.write(Purpose::Completion, |transaction| {
            transaction.put_record(STATE, HOLD, &hold_record(hold))
        })
    }
}
