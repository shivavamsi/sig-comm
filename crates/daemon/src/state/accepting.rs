//! Whether an app's request to send is accepted. It is answered with a send ID only once all of it
//! is saved, and asking again under the same client ID makes nothing new.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::SendRequest;
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::client_request::{ClientId, Repeat};
use sig_comm_core::formatting::{FormatError, parts_of};
use sig_comm_core::limits::DEFAULT_SEND_LIFETIME;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::send_permission::{
    GroupChat, SendRefusal, refusal_to_accept, refusal_to_accept_group,
};
use sig_comm_core::send_request::Asked;
use sig_comm_core::send_state::{Quoted, SendId};
use sig_comm_core::text_message::EventId;
use sig_comm_core::trust::ApprovalId;
use sig_comm_platform::random::random_bytes;
use sig_comm_store::{AppSend, NewSend, Owner, StoreError};

use super::apps::{self, SessionKey};
use super::delivering::unusable;
use super::sending::Chat;
use super::{DaemonState, Operation};
use crate::log_files::record;

fn refusal(refused: SendRefusal) -> Rejection {
    match refused {
        SendRefusal::Unavailable => Rejection::Unavailable,
        // The protocol has no word of its own for a suspended chat, and tells an app no more of it.
        SendRefusal::DeniedChat | SendRefusal::Suspended => Rejection::DeniedChat,
        SendRefusal::TimerUnknown => Rejection::TimerUnknown,
        SendRefusal::TimerActive => Rejection::TimerActive,
        SendRefusal::TextEmpty => Rejection::TextEmpty,
        SendRefusal::TextTooLong => Rejection::TextTooLong,
        SendRefusal::Capacity => Rejection::Capacity,
    }
}

struct SendsTo {
    approval: ApprovalId,
    members: Vec<AccountId>,
}

/// A new request, from a connection that may make it.
struct Request<'a> {
    session: &'a SessionKey,
    assignments: &'a [AssignmentId],
    client_id: &'a ClientId,
    asked: &'a Asked,
}

impl DaemonState {
    /// Gives apps the results of those of their sends that have ended.
    pub(super) fn conclude_app_sends(&mut self) {
        let now = self.clock.now();
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return;
        };
        match store.conclude_app_sends(link.number, now, &self.awaited_by_change) {
            Ok(true) => {
                // A removed app has nobody left to take its results over.
                let number = link.number;
                let cleared = store.routes(number).and_then(|routes| {
                    store.discard_results_outside(number, &apps::scopes_of(&routes))
                });
                if cleared.is_err() {
                    record(LogEvent::ClearingPostponed);
                }
                self.delivery_changes.send_replace(());
            }
            Ok(false) => {}
            Err(_) => record(LogEvent::SendNotSaved),
        }
    }

    pub(super) fn accept_send(
        &mut self,
        session: &SessionKey,
        request: SendRequest,
    ) -> Result<SendId, Rejection> {
        let assignments = self.assignments_of(session)?;
        // Before anything is looked up, so that a request of an earlier link learns nothing.
        if request.scope_id != session.scope {
            return Err(Rejection::StaleScope);
        }
        let asked = Asked {
            chat: request.chat,
            text: request.text,
            format: request.format.unwrap_or_default(),
            quote_id: request.quote_id,
            lifetime: request
                .ttl_ms
                .map_or(DEFAULT_SEND_LIFETIME, Duration::from_millis),
        };
        let now = self.clock.now();
        let is_time_confirmed = self.is_time_confirmed();
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return Err(Rejection::Unavailable);
        };
        // Looked up before the chat, so that a repeat is answered whatever became of the chat.
        let kept = store
            .client_request(link.number, &session.scope, &request.client_id)
            .map_err(unusable)?;
        match Repeat::of(kept.as_ref(), &asked, is_time_confirmed.then_some(now)) {
            Repeat::Same(send) => Ok(send),
            Repeat::Conflict => Err(Rejection::Conflict),
            Repeat::New => self.accept_new(
                &Request {
                    session,
                    assignments: &assignments,
                    client_id: &request.client_id,
                    asked: &asked,
                },
                now,
                is_time_confirmed,
            ),
        }
    }

    fn accept_new(
        &mut self,
        request: &Request<'_>,
        now: SystemTime,
        is_time_confirmed: bool,
    ) -> Result<SendId, Rejection> {
        // A send taken by a wrong time of day would outlive its lifetime.
        if !self.is_clock_certain() {
            return Err(Rejection::Unavailable);
        }
        // Whether or not Signal can be reached.
        let link = self.link_to_accept_for().ok_or(Rejection::Unavailable)?;
        let directory = Arc::clone(&self.directory.borrow());
        let (chat, assignment) = directory
            .apps
            .iter()
            .find(|app| app.name == request.session.app)
            .and_then(|app| self.chat_of(app, &request.asked.chat))
            .filter(|&(chat, _)| request.session.chat.is_none_or(|(only, _)| only == chat))
            .ok_or(Rejection::DeniedChat)?;
        let audience = self.audience_of(link, chat)?;
        let quoted = self.quoted(link, chat, request)?;
        let parts =
            parts_of(&request.asked.text, request.asked.format).map_err(
                |refused| match refused {
                    FormatError::Empty => Rejection::TextEmpty,
                    FormatError::TooLong => Rejection::TextTooLong,
                },
            )?;
        let random = || random_bytes().map_err(|_cause| Rejection::Unavailable);
        let send = NewSend {
            id: SendId::from_bytes(random()?),
            event: EventId::from_bytes(random()?),
            approval: audience.approval,
            chat,
            expires: now
                .checked_add(request.asked.lifetime)
                .ok_or(Rejection::Unavailable)?,
            parts: &parts,
            members: &audience.members,
        };
        let accepted = AppSend {
            scope: &request.session.scope,
            client_id: request.client_id,
            asked: request.asked,
            quoted,
            assignment,
            send,
        };
        let scopes: Vec<_> = directory.apps.iter().map(|app| app.scope.clone()).collect();
        let (store, _) = self.current_link(link).ok_or(Rejection::Unavailable)?;
        store
            .accept_app_send(link, &accepted, &scopes, now, is_time_confirmed)
            .map_err(|error| match error {
                StoreError::Full | StoreError::LimitReached(_) => Rejection::Capacity,
                _ => Rejection::Unavailable,
            })?;
        let id = send.id;
        self.send_changes.send_replace(());
        Ok(id)
    }

    /// Under which approval, and for which members of a group, a send to `chat` is accepted.
    fn audience_of(&mut self, link: LinkNumber, chat: ChatId) -> Result<SendsTo, Rejection> {
        let (store, from) = self.current_link(link).ok_or(Rejection::Unavailable)?;
        let Some(group) = store.group_in_chat(link, chat).map_err(unusable)? else {
            let known = Chat::read(store, from, chat.contact()).map_err(unusable)?;
            if let Some(refused) = refusal_to_accept(known.state()) {
                return Err(refusal(refused));
            }
            let contact = known.contact.ok_or(Rejection::DeniedChat)?;
            return Ok(SendsTo {
                approval: contact.approval,
                members: Vec::new(),
            });
        };
        let ours = from.account();
        let is_suspended = store.has_suspended_member(ours, &group).map_err(unusable)?;
        let chat = GroupChat {
            group: &group,
            is_suspended,
        };
        if let Some(refused) = refusal_to_accept_group(chat) {
            return Err(refusal(refused));
        }
        let members: Vec<AccountId> = group.audience.recipients(&group.membership, ours).collect();
        // Without Signal's word on its members, or with nobody else in it, nothing is queued.
        if self.memberships.is_unconfirmable(group.id) || members.is_empty() {
            return Err(Rejection::Unavailable);
        }
        Ok(SendsTo {
            approval: group.approval,
            members,
        })
    }

    /// What the request quotes, which has to wait for this app in this chat.
    fn quoted(
        &mut self,
        link: LinkNumber,
        chat: ChatId,
        request: &Request<'_>,
    ) -> Result<Option<Quoted>, Rejection> {
        let Some(written) = &request.asked.quote_id else {
            return Ok(None);
        };
        let event = EventId::as_written(written).ok_or(Rejection::InvalidQuote)?;
        let owner = Owner {
            scope: &request.session.scope,
            assignments: request.assignments,
            chat: Some(chat),
        };
        let (store, _) = self.current_link(link).ok_or(Rejection::Unavailable)?;
        store
            .quotable(link, &owner, chat, event)
            .map_err(unusable)?
            .map(Some)
            .ok_or(Rejection::InvalidQuote)
    }
}
