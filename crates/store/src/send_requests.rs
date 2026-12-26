//! What apps asked to have sent. Under each app's client ID stands the send it made, so that asking
//! again makes no second one. What was asked is kept until the send has its result, and the ID for
//! a day after that.

use std::time::SystemTime;

use sig_comm_core::assignment::{AssignmentId, Routes};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::{ClientId, Kept, ScopeId, TextFormat};
use sig_comm_core::fair_share::{self, Usage};
use sig_comm_core::limits::{CLIENT_ID_WINDOW, Collection};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::send_request::Asked;
use sig_comm_core::send_state::{Quoted, SendId, SendResult};
use sig_comm_core::text_message::EventId;
use sig_comm_core::withdrawal::still_covered;

use crate::account::milliseconds_since_1970;
use crate::delivery::{AppResult, push_text, result_scopes, save_app_result, take_text};
use crate::outgoing::{NewSend, queue, unfinished_sends};
use crate::protocol::{LinkChange, Reader};
use crate::{Purpose, Store, StoreError, Transaction};

const RECORD_VERSION: u8 = 1;
const KEPT: Collection = Collection::ClientIds;
/// The IDs of sends that have their result, by when, so that the old ones can be let go.
const ENDED: Collection = Collection::ClientIdOrder;
/// Which app asked for each send that has no result yet.
const ORIGINS: Collection = Collection::AppSends;
const RESULTS: Collection = Collection::Results;
/// More than are added at once, so that what has grown too old is cleared as fast as it ages.
const CLEARED_AT_ONCE: usize = 4;
/// What each forgets may be long, and one transaction holds 1,000,000 bytes.
const CONCLUDED_AT_ONCE: usize = 10;
const TIME_BYTES: usize = 8;

/// An app's request, to be saved with the send it makes.
#[derive(Debug, Clone, Copy)]
pub struct AppSend<'request> {
    pub scope: &'request ScopeId,
    pub client_id: &'request ClientId,
    pub asked: &'request Asked,
    pub quoted: Option<Quoted>,
    /// What routed the chat to the app when this was accepted.
    pub assignment: AssignmentId,
    pub send: NewSend<'request>,
}

/// Whose a send is, and the message it quotes.
struct Origin {
    chat: ChatId,
    assignment: AssignmentId,
    scope: ScopeId,
    client_id: ClientId,
    quoted: Option<Quoted>,
}

fn damaged<Cause>(_cause: Cause) -> StoreError {
    StoreError::Unavailable
}

/// The scope and client ID, each after its length, so that one app's records stand together.
fn scoped(scope: &ScopeId, client_id: Option<&ClientId>) -> Result<Vec<u8>, StoreError> {
    let mut key = Vec::new();
    push_text(&mut key, scope.as_str())?;
    if let Some(client_id) = client_id {
        key.extend(client_id.as_str().as_bytes());
    }
    Ok(key)
}

fn unfinished_record(send: SendId, asked: &Asked) -> Result<Vec<u8>, StoreError> {
    let mut record = vec![RECORD_VERSION];
    record.extend(send.bytes());
    record.extend(0_u64.to_be_bytes());
    let lifetime = u64::try_from(asked.lifetime.as_millis()).map_err(damaged)?;
    record.extend(lifetime.to_be_bytes());
    record.push(match asked.format {
        TextFormat::Plain => 0,
        TextFormat::Markdown => 1,
    });
    push_text(&mut record, &asked.chat.to_string())?;
    // An empty one stands for none, as a quote is checked before it is saved.
    push_text(&mut record, asked.quote_id.as_deref().unwrap_or_default())?;
    record.extend(asked.text.as_bytes());
    Ok(record)
}

fn ended_record(send: SendId, at: SystemTime) -> Vec<u8> {
    let at = milliseconds_since_1970(at).to_be_bytes();
    [&[RECORD_VERSION], send.bytes().as_slice(), &at].concat()
}

fn kept_from(record: &[u8]) -> Result<Kept, StoreError> {
    let mut reader = Reader(record);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let send = SendId::from_bytes(reader.take()?);
    let at = reader.time()?;
    // No send ended in 1970, so that stands for one that has not.
    if at != SystemTime::UNIX_EPOCH {
        return Ok(Kept::Ended { send, at });
    }
    let lifetime = std::time::Duration::from_millis(u64::from_be_bytes(reader.take()?));
    let format = match reader.take::<1>()? {
        [0] => TextFormat::Plain,
        [1] => TextFormat::Markdown,
        _ => return Err(StoreError::Unavailable),
    };
    let chat = Name::parse(&take_text(&mut reader)?).ok_or(StoreError::Unavailable)?;
    let quote_id = Some(take_text(&mut reader)?).filter(|quote| !quote.is_empty());
    let text = String::from_utf8(reader.0.to_vec()).map_err(damaged)?;
    Ok(Kept::Unfinished {
        send,
        asked: Asked {
            chat,
            text,
            format,
            quote_id,
            lifetime,
        },
    })
}

fn origin_record(origin: &Origin) -> Result<Vec<u8>, StoreError> {
    let mut record = vec![RECORD_VERSION];
    record.extend(origin.chat.bytes());
    record.extend(origin.assignment.bytes());
    push_text(&mut record, origin.scope.as_str())?;
    push_text(&mut record, origin.client_id.as_str())?;
    if let Some(quoted) = origin.quoted {
        record.extend(quoted.author.bytes());
        record.extend(quoted.sent_milliseconds.to_be_bytes());
    }
    Ok(record)
}

fn origin_from(record: &[u8]) -> Result<Origin, StoreError> {
    let mut reader = Reader(record);
    if reader.take::<1>()? != [RECORD_VERSION] {
        return Err(StoreError::Unavailable);
    }
    let chat = ChatId::from_bytes(reader.take()?);
    let assignment = AssignmentId::from_bytes(reader.take()?);
    let scope = ScopeId::parse(&take_text(&mut reader)?).ok_or(StoreError::Unavailable)?;
    let client_id = ClientId::parse(&take_text(&mut reader)?).ok_or(StoreError::Unavailable)?;
    let quoted = if reader.0.is_empty() {
        None
    } else {
        Some(Quoted {
            author: AccountId::from_bytes(reader.take()?),
            sent_milliseconds: u64::from_be_bytes(reader.take()?),
        })
    };
    Ok(Origin {
        chat,
        assignment,
        scope,
        client_id,
        quoted,
    })
}

fn origin(
    transaction: &Transaction<'_>,
    link: LinkNumber,
    send: SendId,
) -> Result<Option<Origin>, StoreError> {
    transaction
        .record(ORIGINS, &link.key(send.bytes()))?
        .map(|record| origin_from(&record))
        .transpose()
}

/// Every send with no result that an app asked for, with whose it is.
fn origins(
    transaction: &Transaction<'_>,
    link: LinkNumber,
) -> Result<Vec<(SendId, Origin)>, StoreError> {
    transaction
        .records_with_prefix(ORIGINS, &link.key(&[]))?
        .into_iter()
        .map(|(key, value)| {
            let send = key.last_chunk().ok_or(StoreError::Unavailable)?;
            Ok((SendId::from_bytes(*send), origin_from(&value)?))
        })
        .collect()
}

/// The place in the order of an ID whose send ended at `at`.
fn order_key(link: LinkNumber, at: SystemTime, id: &[u8]) -> Vec<u8> {
    let at = milliseconds_since_1970(at).to_be_bytes();
    link.key(&[at.as_slice(), id].concat())
}

/// Removes the client IDs whose time is over, a few at a time.
fn clear_old(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    now: SystemTime,
) -> Result<(), StoreError> {
    let Some(cutoff) = now.checked_sub(CLIENT_ID_WINDOW) else {
        return Ok(());
    };
    let bound = link.key(&(milliseconds_since_1970(cutoff) + 1).to_be_bytes());
    for (entry, _) in transaction.records_below(ENDED, &bound, CLEARED_AT_ONCE)? {
        let (link_bytes, rest) = entry
            .split_first_chunk::<8>()
            .ok_or(StoreError::Unavailable)?;
        let key = rest.get(TIME_BYTES..).ok_or(StoreError::Unavailable)?;
        transaction.delete_record(KEPT, &[link_bytes.as_slice(), key].concat())?;
        transaction.delete_record(ENDED, &entry)?;
    }
    Ok(())
}

/// Whether the app of `scope` may have one more of the room that the apps of `scopes` share, of
/// which `taken` of `limit` places are used.
fn has_share(
    limit: usize,
    taken: usize,
    scope: &ScopeId,
    scopes: &[ScopeId],
    used_by: impl Fn(&ScopeId) -> Result<usize, StoreError>,
) -> Result<bool, StoreError> {
    if taken >= limit {
        return Ok(false);
    }
    // Below half of the room no share can be short, so nothing is counted app by app.
    if taken < limit / 2 {
        return Ok(true);
    }
    let places = |places| Usage { places, bytes: 0 };
    let own = used_by(scope)?;
    let others = scopes
        .iter()
        .filter(|&other| other != scope)
        .map(|other| used_by(other).map(places))
        .collect::<Result<Vec<_>, _>>()?;
    let known = others.iter().fold(own, |sum, other| sum + other.places);
    Ok(fair_share::has_room(
        places(limit),
        scopes.len(),
        places(own),
        &others,
        places(taken.saturating_sub(known)),
        0,
    ))
}

/// The send's result, for the app that asked, and nothing of what it asked but its ID.
fn conclude(
    transaction: &mut Transaction<'_>,
    link: LinkNumber,
    send: SendId,
    asked_by: &Origin,
    now: SystemTime,
) -> Result<(), StoreError> {
    let Some(record) = transaction.record(RESULTS, send.bytes())? else {
        return Ok(());
    };
    let (event, result) = record
        .split_first_chunk()
        .and_then(|(event, result)| {
            Some((EventId::from_bytes(*event), SendResult::from_bytes(result)?))
        })
        .ok_or(StoreError::Unavailable)?;
    let result = AppResult {
        event,
        send,
        scope: asked_by.scope.clone(),
        chat: asked_by.chat,
        client_id: asked_by.client_id.clone(),
        result,
    };
    save_app_result(transaction, link, &result)?;
    transaction.delete_record(ORIGINS, &link.key(send.bytes()))?;
    let id = scoped(&asked_by.scope, Some(&asked_by.client_id))?;
    transaction.put_record(KEPT, &link.key(&id), &ended_record(send, now))?;
    transaction.put_record(ENDED, &order_key(link, now, &id), &[])
}

impl LinkChange<'_, '_> {
    /// What the send quotes, while it has no result.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn quoted_by(&mut self, send: SendId) -> Result<Option<Quoted>, StoreError> {
        let found = origin(self.transaction, self.link, send);
        self.noted(found)
            .map(|origin| origin.and_then(|origin| origin.quoted))
    }
}

impl Store {
    /// What is kept under an app's client ID.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn client_request(
        &self,
        link: LinkNumber,
        scope: &ScopeId,
        client_id: &ClientId,
    ) -> Result<Option<Kept>, StoreError> {
        let key = link.key(&scoped(scope, Some(client_id))?);
        self.read(|transaction| {
            transaction
                .record(KEPT, &key)?
                .map(|record| kept_from(&record))
                .transpose()
        })
    }

    /// Accepts an app's send, with its client ID and room for every part and for its result.
    /// `scopes` are those of the apps that share the room. Old client IDs are cleared only when
    /// `is_time_confirmed`, as a wrong time would make recent ones look old.
    ///
    /// # Errors
    /// Stores nothing when a limit or the app's share of it is reached, or the data budget is used
    /// up.
    pub fn accept_app_send(
        &mut self,
        link: LinkNumber,
        request: &AppSend<'_>,
        scopes: &[ScopeId],
        now: SystemTime,
        is_time_confirmed: bool,
    ) -> Result<(), StoreError> {
        let id = scoped(request.scope, Some(request.client_id))?;
        let key = link.key(&id);
        let kept = unfinished_record(request.send.id, request.asked)?;
        let origin = origin_record(&Origin {
            chat: request.send.chat,
            assignment: request.assignment,
            scope: request.scope.clone(),
            client_id: request.client_id.clone(),
            quoted: request.quoted,
        })?;
        self.write(Purpose::NewWork, |transaction| {
            if is_time_confirmed {
                clear_old(transaction, link, now)?;
            }
            // One whose time is over may not have been reached yet, and leaves its place.
            if let Some(record) = transaction.record(KEPT, &key)? {
                if let Kept::Ended { at, .. } = kept_from(&record)? {
                    transaction.delete_record(ENDED, &order_key(link, at, &id))?;
                }
                transaction.delete_record(KEPT, &key)?;
            }
            let ids_of = |scope: &ScopeId| {
                transaction.count_with_prefix(KEPT, &link.key(&scoped(scope, None)?))
            };
            let taken = transaction.count_records(KEPT)?;
            if !has_share(KEPT.limit(), taken, request.scope, scopes, ids_of)? {
                return Err(StoreError::LimitReached(KEPT));
            }
            let taken = transaction.count_records(RESULTS)? + unfinished_sends(transaction, link)?;
            let results_of = |scope: &ScopeId| {
                let unfinished = origins(transaction, link)?
                    .iter()
                    .filter(|(_, origin)| origin.scope == *scope)
                    .count();
                let waiting = result_scopes(transaction, link)?
                    .iter()
                    .filter(|&of| of == scope)
                    .count();
                Ok(unfinished + waiting)
            };
            if !has_share(RESULTS.limit(), taken, request.scope, scopes, results_of)? {
                return Err(StoreError::LimitReached(RESULTS));
            }
            queue(transaction, link, &request.send, now)?;
            transaction.put_record(KEPT, &key, &kept)?;
            transaction.put_record(ORIGINS, &link.key(request.send.id.bytes()), &origin)
        })
    }

    /// The sends without a result that were asked for under an assignment that is no longer
    /// among `routes`.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn unrouted_sends(
        &self,
        link: LinkNumber,
        routes: &Routes,
    ) -> Result<Vec<SendId>, StoreError> {
        let origins = self.read(|transaction| origins(transaction, link))?;
        Ok(origins
            .into_iter()
            .filter(|(_, origin)| !still_covered(routes, origin.assignment))
            .map(|(send, _)| send)
            .collect())
    }

    /// Each send that has no result yet and that an app asked for, with the app's scope.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    pub fn app_sends(&self, link: LinkNumber) -> Result<Vec<(SendId, ScopeId)>, StoreError> {
        let origins = self.read(|transaction| origins(transaction, link))?;
        Ok(origins
            .into_iter()
            .map(|(send, origin)| (send, origin.scope))
            .collect())
    }

    /// Gives each app the result of each of its sends that has got one, and forgets what the send
    /// asked. Those of `held` wait for another time. It is safe to repeat. Says whether any app
    /// got one.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written, leaving the rest for another time.
    pub fn conclude_app_sends(
        &mut self,
        link: LinkNumber,
        now: SystemTime,
        held: &[SendId],
    ) -> Result<bool, StoreError> {
        let ready = self.read(|transaction| {
            if transaction.count_records(ORIGINS)? == 0 {
                return Ok(Vec::new());
            }
            let mut ready = Vec::new();
            for (send, origin) in origins(transaction, link)? {
                if !held.contains(&send) && transaction.record(RESULTS, send.bytes())?.is_some() {
                    ready.push((send, origin));
                }
            }
            Ok(ready)
        })?;
        for chunk in ready.chunks(CONCLUDED_AT_ONCE) {
            // It frees what was asked, so it must go through when there is no room.
            self.write(Purpose::Completion, |transaction| {
                chunk
                    .iter()
                    .try_for_each(|(send, origin)| conclude(transaction, link, *send, origin, now))
            })?;
        }
        Ok(!ready.is_empty())
    }
}
