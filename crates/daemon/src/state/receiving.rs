//! What becomes of a message Signal delivered: an event for an app, a counted discard or nothing.
//! It is saved in one change with the session step, and only then may Signal forget the message.

use std::time::{Duration, SystemTime};

use sig_comm_core::account::RecordKind;
use sig_comm_core::admission::{Admission, DiscardReason, Meaning, admit};
use sig_comm_core::assignment::{Assignment, Routes};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::MAXIMUM_TEXT_BYTES;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::protocol_error::{ProtocolFailure, StepFailure};
use sig_comm_core::protocol_records::{
    OurIdentity, PeerDevice, ProtocolRecords, RecordKey, RecordsFailure,
};
use sig_comm_core::repair::{Remedy, remedy};
use sig_comm_core::signal_service::Envelope;
use sig_comm_core::text_message::{EventId, IncomingEvent};
use sig_comm_core::trust::{Contact, Identity, Standing, standing};
use sig_comm_platform::random::random_bytes;
use sig_comm_signal::content::{self, Writer};
use sig_comm_signal::envelope::{Address, Form, FromDevice, Origin, open};
use sig_comm_signal::identity::public_identity;
use sig_comm_signal::sessions::{
    Peer, RetryRequest, Us, archive_if_current, decrypt, read_retry_request, retry_request,
    set_aside,
};
use sig_comm_store::{LinkChange, LinkRecord, StoreError};

use super::apps::Shares;
use super::{DaemonState, Operation};
use crate::log_files::record;
use crate::panic_hook::contain;

/// What is to be done with a message once the state has seen it.
#[derive(Debug)]
pub enum Verdict {
    /// What it meant is saved, or it meant nothing, so Signal may forget it.
    Acknowledge(Envelope),
    /// Signal must keep it.
    Hold(Envelope),
}

/// Whose device a message comes from, and what that allows.
enum Correspondent {
    Contact(Contact),
    /// Another device of our account, which presents our own identity.
    OurDevice(Identity),
}

impl Correspondent {
    const fn identity(&self) -> Identity {
        match self {
            Self::Contact(contact) => contact.identity,
            Self::OurDevice(identity) => *identity,
        }
    }

    const fn writer(&self) -> Writer {
        match self {
            Self::Contact(_) => Writer::Contact,
            Self::OurDevice(_) => Writer::OurDevice,
        }
    }
}

/// A message that is to be read, from someone who may be heard.
struct Heard {
    server_id: ServerId,
    sent_milliseconds: Option<u64>,
    server_milliseconds: Option<u64>,
    arrived: SystemTime,
    from: FromDevice,
    correspondent: Correspondent,
}

/// Our own trouble, for which the message waits.
fn unsaved<Cause>(_cause: Cause) -> StepFailure {
    StepFailure::Records(RecordsFailure)
}

/// Our side of the conversation, when the message was written to one of our identities.
fn addressed(active: &LinkRecord, address: Address) -> Option<Us> {
    let ours = active.credentials.account;
    let (identity, account) = match address {
        Address::Unstated => (OurIdentity::Account, ours),
        Address::Account(account) if account == ours => (OurIdentity::Account, account),
        Address::PhoneNumber(account) if account == active.phone_identity => {
            (OurIdentity::Phone, account)
        }
        Address::Account(_) | Address::PhoneNumber(_) => return None,
    };
    Some(Us {
        identity,
        account,
        device: active.credentials.device,
    })
}

/// Keeps whether a contact writes to the phone number's identity, which the next messages to
/// them then tie to the account's.
fn note_address(
    records: &mut dyn ProtocolRecords,
    addressed_to: OurIdentity,
    contact: AccountId,
) -> Result<(), RecordsFailure> {
    let key = RecordKey::WritesToPhoneNumber(contact);
    let is_noted = records.record(key)?.is_some();
    match addressed_to {
        OurIdentity::Phone if !is_noted => records.save(key, &[]),
        OurIdentity::Account if is_noted => records.remove(key),
        OurIdentity::Phone | OurIdentity::Account => Ok(()),
    }
}

/// Runs the session step, and says what the message amounts to.
fn meaning_of(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    heard: &Heard,
) -> Result<Meaning, StepFailure> {
    let device = PeerDevice {
        account: heard.from.sender.account,
        device: heard.from.device,
    };
    let discarded = |reason| Meaning::Discard {
        reason,
        timer: None,
    };
    Ok(match heard.from.form {
        Form::Group => discarded(DiscardReason::Unsupported),
        // A request to send again is Signal's housekeeping. Nothing else comes unencrypted.
        Form::Plaintext => match read_retry_request(&heard.from.content) {
            Some(asked) => {
                heed_resend_request(change, us, device, &asked)?;
                Meaning::Control { timer: None }
            }
            None => discarded(DiscardReason::Unreadable),
        },
        Form::Session(kind) => {
            let peer = Peer {
                device,
                identity: heard.correspondent.identity(),
            };
            let plaintext = decrypt(change, us, peer, kind, &heard.from.content)?;
            if matches!(heard.correspondent, Correspondent::Contact(_)) {
                note_address(change, us.identity, device.account)?;
            }
            let writer = heard.correspondent.writer();
            content::read(&plaintext, heard.sent_milliseconds, writer)
        }
    })
}

/// Keeps the newest timer of a direct chat with a contact.
fn learn_timer(
    change: &mut LinkChange<'_, '_>,
    meaning: &Meaning,
    sender: AccountId,
) -> Result<(), StoreError> {
    let (chat, seen) = match meaning {
        Meaning::SentByUs { to, timer } => (*to, *timer),
        Meaning::Text { timer, .. }
        | Meaning::Discard { timer, .. }
        | Meaning::Control { timer } => (sender, *timer),
    };
    let Some(seen) = seen else {
        return Ok(());
    };
    if change.contact(chat)?.is_none() {
        return Ok(());
    }
    match ChatTimer::updated(change.chat_timer(chat)?, seen) {
        Some(timer) => change.save_chat_timer(chat, timer),
        None => Ok(()),
    }
}

/// Whether the sender of a message that could not be read is asked for it again.
enum Repair {
    NotCalledFor,
    /// Their allowance is used up.
    UsedUp,
    /// With this, which is to be sent unencrypted. Our session with their device is set aside.
    Ask(Vec<u8>),
}

/// Only a contact is ever asked, and only within their allowance.
fn repair(
    change: &mut LinkChange<'_, '_>,
    identity: OurIdentity,
    heard: &Heard,
    failure: ProtocolFailure,
) -> Result<Repair, StoreError> {
    let (Correspondent::Contact(_), Form::Session(kind), Some(sent)) = (
        &heard.correspondent,
        heard.from.form,
        heard.sent_milliseconds,
    ) else {
        return Ok(Repair::NotCalledFor);
    };
    let Some(request) = retry_request(&heard.from.content, kind, sent, heard.from.device) else {
        return Ok(Repair::NotCalledFor);
    };
    let device = PeerDevice {
        account: heard.from.sender.account,
        device: heard.from.device,
    };
    let mut history = change.repair_history(device.account)?;
    match remedy(failure, true, &mut history, device.device, heard.arrived) {
        Remedy::Repair => {}
        Remedy::Discard if failure == ProtocolFailure::Repairable => return Ok(Repair::UsedUp),
        Remedy::Discard | Remedy::Suspend => return Ok(Repair::NotCalledFor),
    }
    set_aside(change, identity, device).map_err(|_noted| StoreError::Unavailable)?;
    change.save_repair_history(device.account, &history)?;
    Ok(Repair::Ask(request))
}

/// Starts anew with a device that could not read what we sent in the current session. No text is
/// kept to send again.
fn heed_resend_request(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    device: PeerDevice,
    asked: &RetryRequest,
) -> Result<(), StepFailure> {
    // Another device of ours may have sent what they could not read.
    if asked.device != Some(us.device) {
        return Ok(());
    }
    match &asked.ratchet_key {
        Some(ratchet_key) => {
            archive_if_current(change, us.identity, device, ratchet_key).map(|_| ())
        }
        None => Ok(()),
    }
}

/// What became of a text that was for an app.
enum Placed {
    NotForAnApp,
    /// Apps for which even a maximum-size message would still fit.
    Saved(Vec<Name>),
    /// Its app's share of the room is used up, so it waits at Signal.
    NoRoom(Name),
}

/// The time that so many milliseconds since 1970 name.
fn time_of(milliseconds: u64) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(milliseconds))
}

/// The online assignments for this message and the reason to report if there are none.
fn recipients_for<'a>(
    routes: &'a Routes,
    sender: AccountId,
    sent: Option<SystemTime>,
    listening: &[Name],
) -> (Vec<&'a Assignment>, DiscardReason) {
    let mut reason = DiscardReason::Unassigned;
    let mut recipients = Vec::new();
    for assignment in routes
        .assignments
        .iter()
        .filter(|route| route.chat == sender)
    {
        if reason == DiscardReason::Unassigned {
            reason = DiscardReason::Withdrawn;
        }
        if !assignment.began_after(sent) {
            reason = DiscardReason::NoListener;
            if listening.contains(&assignment.app) {
                recipients.push(assignment);
            }
        }
    }
    (recipients, reason)
}

/// Saves what a message that was read amounts to.
fn save(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    heard: &Heard,
    limit: u32,
    shares: Shares<'_>,
    listening: &[Name],
    placed: &mut Placed,
) -> Result<(), StepFailure> {
    let meaning = meaning_of(change, us, heard)?;
    let sender = heard.from.sender.account;
    learn_timer(change, &meaning, sender).map_err(unsaved)?;
    let accepted = change.accepted_times(sender).map_err(unsaved)?;
    match admit(meaning, &accepted, heard.arrived, limit) {
        Admission::Save(text, times) => {
            // Only what a contact wrote can be a text for an app.
            let Correspondent::Contact(contact) = &heard.correspondent else {
                return Ok(());
            };
            let sent = heard.server_milliseconds.and_then(time_of);
            let (recipients, reason) = recipients_for(shares.routes, sender, sent, listening);
            let Some((first, others)) = recipients.split_first() else {
                return change
                    .count_discard(reason, &[], heard.arrived)
                    .map_err(unsaved);
            };
            let mut waiting = change.waiting_sizes().map_err(unsaved)?;
            let bytes = text.as_str().len();
            for assignment in &recipients {
                if !shares.have_room(&assignment.app, &waiting, bytes) {
                    *placed = Placed::NoRoom(assignment.app.clone());
                    return Err(StepFailure::Records(RecordsFailure));
                }
                waiting.push(sig_comm_store::WaitingText {
                    sequence: 0,
                    chat: sender,
                    assignment: Some(assignment.id),
                    bytes: u64::try_from(bytes).map_err(unsaved)?,
                });
            }
            *placed = Placed::Saved(
                recipients
                    .iter()
                    .filter(|assignment| {
                        shares.have_room(&assignment.app, &waiting, MAXIMUM_TEXT_BYTES)
                    })
                    .map(|assignment| assignment.app.clone())
                    .collect(),
            );
            let mut copies = Vec::with_capacity(others.len());
            for assignment in others {
                copies.push((
                    assignment.id,
                    EventId::from_bytes(random_bytes().map_err(unsaved)?),
                ));
            }
            let sent_at = heard.sent_milliseconds.and_then(time_of);
            let event = IncomingEvent {
                id: EventId::from_bytes(random_bytes().map_err(unsaved)?),
                server_id: heard.server_id,
                sender,
                approval: contact.approval,
                assignment: Some(first.id),
                sent_at,
                received_at: heard.arrived,
                text,
            };
            change
                .save_accepted_times(sender, &times)
                .map_err(unsaved)?;
            change.save_for_listeners(&event, &copies).map_err(unsaved)
        }
        Admission::Discard(reason) => {
            let apps: Vec<_> = shares
                .routes
                .assignments
                .iter()
                .filter(|route| route.chat == sender)
                .map(|route| &route.app)
                .collect();
            change
                .count_discard(reason, &apps, heard.arrived)
                .map_err(unsaved)
        }
        Admission::Nothing => Ok(()),
    }
}

impl DaemonState {
    pub(super) fn receive(
        &mut self,
        link: LinkNumber,
        envelope: Envelope,
        arrived: SystemTime,
    ) -> Verdict {
        // A defect that one message brings to light must not stop the others from being received.
        let is_done =
            contain(|| self.take_in(link, envelope.content(), arrived)).unwrap_or_else(|| {
                record(LogEvent::MessageFault);
                self.discard(DiscardReason::InternalFault, arrived)
            });
        // What could not be saved stays with Signal.
        if is_done.unwrap_or(false) {
            Verdict::Acknowledge(envelope)
        } else {
            Verdict::Hold(envelope)
        }
    }

    pub(super) fn note_receiving(&mut self, is_paused: bool) {
        self.warnings.record_receiving_paused(is_paused);
        record(if is_paused {
            LogEvent::ReceivingPaused
        } else {
            LogEvent::ReceivingResumed
        });
    }

    /// Whether the message is dealt with for good. What it led to is saved by then.
    fn take_in(
        &mut self,
        link: LinkNumber,
        content: &[u8],
        arrived: SystemTime,
    ) -> Result<bool, StoreError> {
        self.save_denials();
        // While a suspension cannot be saved, nothing is taken in.
        if !self.unsaved_denials.is_empty() {
            return Ok(false);
        }
        let Operation::Running {
            store,
            link: Some(active),
            ..
        } = &self.operation
        else {
            return Ok(false);
        };
        if active.number != link || active.is_removed {
            return Ok(false);
        }
        let ours = active.credentials.account;
        let Some(key) = store.protocol_record(link, RecordKind::AccountIdentity, 0)? else {
            return Ok(false);
        };
        let Ok(opened) = open(content, &key, &self.trust_roots) else {
            return Ok(false);
        };
        let Ok(delivery) = opened else {
            return self.discard(DiscardReason::Unreadable, arrived);
        };
        if store.has_delivery(link, delivery.server_id, arrived)? {
            return Ok(true);
        }
        let from = match delivery.origin {
            Origin::Receipt => return Ok(true),
            Origin::Unidentified => return self.discard(DiscardReason::Unreadable, arrived),
            Origin::Message(from) => from,
        };
        let sender = from.sender.account;
        let correspondent = if sender == ours {
            let Some(identity) = public_identity(&key) else {
                return Ok(false);
            };
            Correspondent::OurDevice(identity)
        } else {
            let Some(contact) = store.contact(link, sender)? else {
                return self.note_stranger(link, sender, delivery.server_id);
            };
            let is_suspended = store.is_suspended(ours, sender)?;
            match standing(&contact, is_suspended, from.sender.identity) {
                Standing::Trusted => Correspondent::Contact(contact),
                Standing::Suspended => return self.withdraw(link, delivery.server_id, arrived),
                Standing::Changed(seen) => {
                    let is_saved = self.deny(ours, sender, seen);
                    // Until the suspension is saved, the message waits.
                    return if is_saved {
                        self.withdraw(link, delivery.server_id, arrived)
                    } else {
                        Ok(false)
                    };
                }
            }
        };
        let heard = Heard {
            server_id: delivery.server_id,
            sent_milliseconds: delivery.sent_milliseconds,
            server_milliseconds: delivery.server_milliseconds,
            arrived,
            from,
            correspondent,
        };
        self.read_and_save(delivery.addressed_to, &heard)
    }

    fn listeners_for(&self, chat: AccountId) -> Vec<Name> {
        let directory = self.directory.borrow();
        self.listeners
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .filter(|session| {
                session.is_in(&directory) && session.chat.is_none_or(|(only, _)| only == chat)
            })
            .map(|session| session.app.clone())
            .collect()
    }

    /// Changes the session and keeps what the message amounts to in one step, or neither.
    fn read_and_save(&mut self, address: Address, heard: &Heard) -> Result<bool, StoreError> {
        let listening = self.listeners_for(heard.from.sender.account);
        let mut placed = Placed::NotForAnApp;
        let Self {
            operation, routes, ..
        } = self;
        let Operation::Running {
            settings,
            store,
            link: Some(active),
        } = operation
        else {
            return Ok(false);
        };
        let (link, us) = (active.number, addressed(active, address));
        let limit = settings.sender_messages_per_minute();
        let shares = Shares::new(routes, settings);
        let taken = store.take_in(link, |change| {
            match us {
                Some(us) => save(change, us, heard, limit, shares, &listening, &mut placed)?,
                None => change
                    .count_discard(DiscardReason::Unreadable, &[], heard.arrived)
                    .map_err(unsaved)?,
            }
            change
                .remember(heard.server_id, heard.arrived)
                .map_err(unsaved)
        })?;
        match placed {
            Placed::NoRoom(app) => self.note_queue(app, true),
            Placed::Saved(spare) if matches!(taken, Ok(())) => {
                self.delivery_changes.send_replace(());
                for app in spare {
                    self.note_queue(app, false);
                }
            }
            Placed::Saved(_) | Placed::NotForAnApp => {}
        }
        match (taken, us) {
            (Ok(()) | Err(StepFailure::Protocol(ProtocolFailure::Duplicate)), _) => Ok(true),
            // Whatever the attempt changed is gone.
            (Err(StepFailure::Protocol(failure)), Some(us)) => {
                self.give_up_reading(link, us.identity, heard, failure)?;
                Ok(true)
            }
            // What is written to neither identity runs no step that could fail so.
            (Err(StepFailure::Records(_) | StepFailure::Protocol(_)), _) => Ok(false),
        }
    }

    /// Counts a message that cannot be read, remembers it so that it is not taken again, and may
    /// ask for it once more.
    fn give_up_reading(
        &mut self,
        link: LinkNumber,
        identity: OurIdentity,
        heard: &Heard,
        failure: ProtocolFailure,
    ) -> Result<(), StoreError> {
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(());
        };
        let apps: Vec<_> = self
            .routes
            .assignments
            .iter()
            .filter(|route| route.chat == heard.from.sender.account)
            .map(|route| &route.app)
            .collect();
        let repaired = store.attempt(link, |change| {
            change.count_discard(DiscardReason::Unreadable, &apps, heard.arrived)?;
            change.remember(heard.server_id, heard.arrived)?;
            let repaired = repair(change, identity, heard, failure)?;
            if matches!(repaired, Repair::UsedUp) {
                change.count_repair_failure(&apps, heard.arrived)?;
            }
            Ok(repaired)
        })??;
        match repaired {
            Repair::Ask(request) => {
                self.queue_resend_request(link, heard.from.sender.account, request);
            }
            Repair::UsedUp => record(LogEvent::RepairUsedUp),
            Repair::NotCalledFor => {}
        }
        Ok(())
    }

    /// Counts a message of which nothing else is kept.
    fn discard(&mut self, reason: DiscardReason, at: SystemTime) -> Result<bool, StoreError> {
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(false);
        };
        store.record_discard(reason, at)?;
        Ok(true)
    }

    /// Discards what a sender trusted no longer wrote, and remembers the delivery so that
    /// verifying them later does not bring it back.
    fn withdraw(
        &mut self,
        link: LinkNumber,
        id: ServerId,
        at: SystemTime,
    ) -> Result<bool, StoreError> {
        self.discard(DiscardReason::Withdrawn, at)?;
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(false);
        };
        store.remember_discarded(link, id, at)?;
        Ok(true)
    }

    /// Lists the sender, unless too many strangers were listed lately, and remembers the
    /// delivery either way so that approving them later does not bring it back.
    fn note_stranger(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        id: ServerId,
    ) -> Result<bool, StoreError> {
        let is_looked_at = self.stranger_checks.take(self.clock.awake());
        let now = self.clock.now();
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(false);
        };
        // Listed first, so that a stop in between lists them again rather than not at all.
        if is_looked_at {
            match store.note_pending(link, account, now) {
                Ok(()) | Err(StoreError::Full) => {}
                Err(error) => return Err(error),
            }
        }
        match store.remember_discarded(link, id, now) {
            // A stranger for whom there is no room is forgotten, so that they hold nothing up.
            Ok(()) | Err(StoreError::Full) => Ok(true),
            Err(error) => Err(error),
        }
    }
}
