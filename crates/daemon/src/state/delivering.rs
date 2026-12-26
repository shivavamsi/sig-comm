//! What is written to a connected app unasked, and what the app takes over. Whether the app may
//! still have it is decided again for every line.

use std::collections::BTreeSet;
use std::time::SystemTime;

use sig_comm_contract::notification::{
    ChatKind, DeliveryNotice, MessageNotice, Notification, Outcome, notification_line,
};
use sig_comm_contract::rejection::Rejection;
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::delay::is_delayed;
use sig_comm_core::group::Group;
use sig_comm_core::limits::GROUP_ASKING_PAUSE;
use sig_comm_core::link::Moment;
use sig_comm_core::replay::{Next, Replay};
use sig_comm_core::send_state::SendOutcome;
use sig_comm_core::text_message::{EventId, IncomingEvent};
use sig_comm_store::{AppResult, LinkRecord, Owed, Owner, Store, StoreError};

use super::apps::SessionKey;
use super::groups::Memberships;
use super::{DaemonState, Operation};

fn milliseconds(time: SystemTime) -> u64 {
    let since = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

pub(super) fn unusable(_cause: StoreError) -> Rejection {
    Rejection::Unavailable
}

/// The chat as the app is told of it, when its sender may still be heard in it.
struct Heard {
    kind: ChatKind,
    chat_id: String,
    chat: String,
    sender_alias: Option<String>,
}

fn heard(
    store: &Store,
    link: &LinkRecord,
    message: &IncomingEvent,
) -> Result<Option<Heard>, StoreError> {
    let ours = link.credentials.account;
    let contact = store.contact(link.number, message.sender)?;
    let Some(group) = store.group_in_chat(link.number, message.chat)? else {
        let contact = contact.filter(|contact| contact.approval == message.approval);
        return Ok(contact.map(|contact| Heard {
            kind: ChatKind::Direct,
            chat_id: message.sender.to_string(),
            chat: contact.name.to_string(),
            sender_alias: Some(contact.name.to_string()),
        }));
    };
    let is_member = !group.has_left
        && group.approval == message.approval
        && group.membership.has(ours)
        && group.membership.has(message.sender);
    let is_blocked = contact.is_none() && store.is_revoked(ours, message.sender)?;
    Ok((is_member && !is_blocked).then(|| Heard {
        kind: ChatKind::Group,
        chat_id: group.id.to_string(),
        chat: group.name.to_string(),
        sender_alias: contact.map(|contact| contact.name.to_string()),
    }))
}

/// Nothing when the chat is no longer trusted as it was when the message was taken in.
fn message_notice(
    store: &Store,
    link: &LinkRecord,
    message: &IncomingEvent,
    now: Option<SystemTime>,
) -> Result<Option<Notification>, StoreError> {
    let Some(heard) = heard(store, link, message)? else {
        return Ok(None);
    };
    if store.is_suspended(link.credentials.account, message.sender)? {
        return Ok(None);
    }
    Ok(Some(Notification::Message(MessageNotice {
        event_id: message.id.to_string(),
        chat_kind: heard.kind,
        chat_id: heard.chat_id,
        chat: heard.chat,
        sender_id: message.sender.to_string(),
        sender_alias: heard.sender_alias,
        text: message.text.as_str().to_owned(),
        sent_at_ms: message.sent_at.map(milliseconds),
        received_at_ms: milliseconds(message.received_at),
        delayed: is_delayed(message.sent_at, message.received_at, now),
    })))
}

/// The group messages that wait, as each is written only while Signal's word on the members
/// holds. Signal is asked about their groups.
fn held_back(
    memberships: &mut Memberships,
    groups: &[Group],
    owed_chats: Vec<(EventId, ChatId)>,
    now: Moment,
) -> BTreeSet<EventId> {
    let mut held = BTreeSet::new();
    for (event, chat) in owed_chats {
        let group = groups.iter().find(|group| group.id.chat() == chat);
        if let Some(group) = group.filter(|group| !memberships.of(group.id).holds(now)) {
            memberships.want(group.id, now, GROUP_ASKING_PAUSE);
            held.insert(event);
        }
    }
    held
}

fn delivery_notice(result: &AppResult) -> Notification {
    let ended = result.result;
    Notification::Delivery(DeliveryNotice {
        event_id: result.event.to_string(),
        send_id: result.send.to_string(),
        client_id: result.client_id.as_str().to_owned(),
        outcome: match ended.outcome {
            SendOutcome::Sent => Outcome::Sent,
            SendOutcome::Failed => Outcome::Failed,
            SendOutcome::Unknown => Outcome::Unknown,
        },
        reason: ended.reason.map(|reason| reason.name().to_owned()),
        confirmed_parts: ended.confirmed_parts,
        total_parts: ended.total_parts,
        accepted_members: ended.members.map(|members| u32::from(members.accepted)),
        total_members: ended.members.map(|members| u32::from(members.total)),
    })
}

impl DaemonState {
    /// The assignments whose messages the connection may have, as they are now.
    pub(super) fn assignments_of(
        &self,
        session: &SessionKey,
    ) -> Result<Vec<AssignmentId>, Rejection> {
        let directory = self.directory.borrow();
        if !session.is_in(&directory) {
            return Err(Rejection::Unavailable);
        }
        let chats = directory
            .apps
            .iter()
            .filter(|app| app.name == session.app)
            .flat_map(|app| &app.chats);
        Ok(chats
            .filter(|&&chat| session.chat.is_none_or(|only| only == chat))
            .map(|&(_, assignment)| assignment)
            .collect())
    }

    /// What is owed to the app as it introduces itself.
    pub(super) fn replay_of(&self, session: &SessionKey) -> Result<Replay, Rejection> {
        let assignments = self.assignments_of(session)?;
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return Ok(Replay::default());
        };
        let owner = owner(session, &assignments);
        Ok(Replay::new(
            store.owed(link.number, &owner).map_err(unusable)?,
        ))
    }

    /// The next line that the connection is to be written unasked, if any.
    pub(super) fn next_delivery(
        &mut self,
        session: &SessionKey,
        replay: &mut Replay,
    ) -> Result<Option<Vec<u8>>, Rejection> {
        let now = self.is_time_confirmed().then(|| self.clock.now());
        let moment = self.moment();
        let assignments = self.assignments_of(session)?;
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return Ok(None);
        };
        let owner = owner(session, &assignments);
        let owed = store.owed(link.number, &owner).map_err(unusable)?;
        // A group message is written only while Signal's word on the members holds.
        let groups = store.groups(link.number).map_err(unusable)?;
        let held = if groups.is_empty() {
            BTreeSet::new()
        } else {
            let owed_chats = store.owed_chats(link.number, &owner).map_err(unusable)?;
            held_back(&mut self.memberships, &groups, owed_chats, moment)
        };
        while let Some(next) = replay.next(&owed, &held) {
            let event = match next {
                Next::ReplayEnd => {
                    return Ok(Some(notification_line(&Notification::ReplayEnd {})));
                }
                Next::Event(event) => event,
            };
            let item = store
                .owed_item(link.number, &owner, event)
                .map_err(unusable)?;
            let notice = match item {
                // A suspension that could not be saved holds as one that was.
                Some(Owed::Message(message))
                    if !self.is_denial_unsaved(link.credentials.account, message.sender) =>
                {
                    message_notice(store, link, &message, now).map_err(unusable)?
                }
                Some(Owed::Result(result)) => Some(delivery_notice(&result)),
                Some(Owed::Message(_)) | None => None,
            };
            if let Some(notice) = notice {
                return Ok(Some(notification_line(&notice)));
            }
        }
        Ok(None)
    }

    pub(super) fn acknowledge(
        &mut self,
        session: &SessionKey,
        event_id: &str,
    ) -> Result<(), Rejection> {
        let event = EventId::as_written(event_id).ok_or(Rejection::UnknownEvent)?;
        let assignments = self.assignments_of(session)?;
        let now = self.clock.now();
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return Err(Rejection::Unavailable);
        };
        let owner = owner(session, &assignments);
        match store.acknowledge(link.number, &owner, event, now) {
            Ok(true) => Ok(()),
            Ok(false) => Err(Rejection::UnknownEvent),
            Err(_) => Err(Rejection::Unavailable),
        }
    }
}

fn owner<'session>(
    session: &'session SessionKey,
    assignments: &'session [AssignmentId],
) -> Owner<'session> {
    Owner {
        scope: &session.scope,
        assignments,
        chat: session.chat.map(|(chat, _)| chat),
    }
}
