//! What becomes of a message Signal delivered: an event for an app, a counted discard or nothing.
//! It is saved in one change with the session step, and only then may Signal forget the message.

use std::time::{Duration, SystemTime};

use sig_comm_core::account::RecordKind;
use sig_comm_core::admission::{Admission, DiscardReason, Meaning, admit};
use sig_comm_core::assignment::{Assignment, Routes};
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::group::{Group, GroupId, Hearing, hearing, member_standing};
use sig_comm_core::limits::{
    GROUP_ASKING_PAUSE, GROUP_ASKING_PAUSE_FOR_STRANGERS, LONGEST_GROUP_WAIT, MAXIMUM_TEXT_BYTES,
};
use sig_comm_core::link::{AccountId, LinkNumber, Moment};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::protocol_error::{ProtocolFailure, StepFailure};
use sig_comm_core::protocol_records::{
    OurIdentity, PeerDevice, ProtocolRecords, RecordKey, RecordsFailure,
};
use sig_comm_core::repair::{Remedy, remedy};
use sig_comm_core::signal_service::Envelope;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity, Standing, standing};
use sig_comm_platform::random::random_bytes;
use sig_comm_signal::content::{self, GroupContext, Reading, Writer};
use sig_comm_signal::envelope::{Address, Form, FromDevice, Origin, open};
use sig_comm_signal::groups::group_id;
use sig_comm_signal::identity::public_identity;
use sig_comm_signal::sender::Sender;
use sig_comm_signal::sessions::{
    Peer, RetryRequest, Us, archive_if_current, decrypt, decrypt_group, read_retry_request,
    retry_request, set_aside, take_sender_key,
};
use sig_comm_store::{LinkChange, LinkRecord, Store, StoreError};

use super::apps::Shares;
use super::groups::Memberships;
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
    /// No contact, but a confirmed member of an approved group, who is heard only in groups.
    Member(Identity),
}

impl Correspondent {
    const fn identity(&self) -> Identity {
        match self {
            Self::Contact(contact) => contact.identity,
            Self::OurDevice(identity) | Self::Member(identity) => *identity,
        }
    }

    const fn writer(&self) -> Writer {
        match self {
            Self::Contact(_) | Self::Member(_) => Writer::Contact,
            Self::OurDevice(_) => Writer::OurDevice,
        }
    }
}

/// What someone who is no contact is let in as.
enum Gate {
    /// A confirmed member of an approved group.
    Member(Identity),
    /// Nobody we know of.
    Stranger,
    /// Signal has to be asked first, and the message waits.
    Wait,
    /// Refused without being decrypted, and counted under this.
    Refused(DiscardReason),
    /// A member who now shows another identity.
    Changed(Identity),
}

/// What a listed member's message is judged as. `None` while no list that has them can be relied
/// on.
fn listed_gate(
    store: &Store,
    ours: AccountId,
    sender: Sender,
    is_confirmed: bool,
) -> Result<Option<Gate>, StoreError> {
    if store.is_revoked(ours, sender.account)? || store.is_suspended(ours, sender.account)? {
        return Ok(Some(Gate::Refused(DiscardReason::Withdrawn)));
    }
    let pinned = store.member_identity(ours, sender.account)?;
    if let Standing::Changed(seen) = member_standing(pinned, false, sender.identity) {
        return Ok(Some(Gate::Changed(seen)));
    }
    Ok(is_confirmed.then(|| match pinned.or(sender.identity) {
        Some(identity) => Gate::Member(identity),
        None => Gate::Refused(DiscardReason::Unreadable),
    }))
}

/// Whether a message that arrived then may still wait for Signal to say who is in a group.
fn may_still_wait(arrived: SystemTime, now: SystemTime) -> bool {
    now.duration_since(arrived)
        .map_or(true, |age| age < LONGEST_GROUP_WAIT)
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

/// Runs the session step, and says what the message holds.
fn reading_of(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    heard: &Heard,
) -> Result<Reading, StepFailure> {
    let device = PeerDevice {
        account: heard.from.sender.account,
        device: heard.from.device,
    };
    let alone = |meaning| Reading {
        meaning,
        group: None,
        sender_key: None,
        sent_copy: None,
    };
    let unreadable = alone(Meaning::Discard {
        reason: DiscardReason::Unreadable,
        timer: None,
    });
    let writer = heard.correspondent.writer();
    Ok(match heard.from.form {
        Form::Group => {
            let plaintext = decrypt_group(change, device, &heard.from.content)?;
            let reading = content::read(&plaintext, heard.sent_milliseconds, writer);
            // What is encrypted for a group has to say which.
            if reading.group.is_some() || matches!(reading.meaning, Meaning::Control { .. }) {
                reading
            } else {
                unreadable
            }
        }
        // A request to send again is Signal's housekeeping. Nothing else comes unencrypted.
        Form::Plaintext => match read_retry_request(&heard.from.content) {
            Some(asked) => {
                heed_resend_request(change, us, device, &asked)?;
                alone(Meaning::Control { timer: None })
            }
            None => unreadable,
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
            content::read(&plaintext, heard.sent_milliseconds, writer)
        }
    })
}

/// Keeps what a sender's later messages to groups are read with, and holds a member who is no
/// contact to the identity they were first read with.
fn keep_keys(
    change: &mut LinkChange<'_, '_>,
    ours: AccountId,
    heard: &Heard,
    sender_key: Option<&[u8]>,
) -> Result<(), StepFailure> {
    let device = PeerDevice {
        account: heard.from.sender.account,
        device: heard.from.device,
    };
    if let Correspondent::Member(identity) = heard.correspondent
        && change
            .member_identity(ours, device.account)
            .map_err(unsaved)?
            .is_none()
    {
        change
            .save_member_identity(ours, device.account, identity)
            .map_err(unsaved)?;
    }
    let (Some(key), Correspondent::Contact(_) | Correspondent::Member(_)) =
        (sender_key, &heard.correspondent)
    else {
        return Ok(());
    };
    match take_sender_key(change, device, key) {
        // What is no key is left aside, and costs the message nothing.
        Ok(()) | Err(StepFailure::Protocol(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}

/// Keeps the newest timer of a direct chat with a contact.
fn learn_timer(
    change: &mut LinkChange<'_, '_>,
    meaning: &Meaning,
    chat: AccountId,
) -> Result<(), StoreError> {
    let (Meaning::Text { timer, .. } | Meaning::Discard { timer, .. } | Meaning::Control { timer }) =
        meaning;
    let Some(seen) = *timer else {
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

/// Only a contact or a confirmed member of an approved group is ever asked, and only within their
/// allowance.
fn repair(
    change: &mut LinkChange<'_, '_>,
    identity: OurIdentity,
    heard: &Heard,
    failure: ProtocolFailure,
) -> Result<Repair, StoreError> {
    let (
        Correspondent::Contact(_) | Correspondent::Member(_),
        Form::Session(_) | Form::Group,
        Some(sent),
    ) = (
        &heard.correspondent,
        heard.from.form,
        heard.sent_milliseconds,
    )
    else {
        return Ok(Repair::NotCalledFor);
    };
    let form = heard.from.form;
    let Some(request) = retry_request(&heard.from.content, form, sent, heard.from.device) else {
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
    // A group message was not read in the session, which therefore stays.
    if matches!(form, Form::Session(_)) {
        set_aside(change, identity, device).map_err(|_noted| StoreError::Unavailable)?;
    }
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
    /// Signal has to say who is in this group first, so the message waits.
    Unconfirmed(GroupId),
}

/// The time that so many milliseconds since 1970 name.
fn time_of(milliseconds: u64) -> Option<SystemTime> {
    SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(milliseconds))
}

/// The online assignments for this message and the reason to report if there are none.
/// `listening` holds each connected app, with its one chat when it asked for only one.
fn recipients_for<'a>(
    routes: &'a Routes,
    chat: ChatId,
    sent: Option<SystemTime>,
    listening: &[(Name, Option<ChatId>)],
) -> (Vec<&'a Assignment>, DiscardReason) {
    let mut reason = DiscardReason::Unassigned;
    let mut recipients = Vec::new();
    for assignment in routes.assignments.iter().filter(|route| route.chat == chat) {
        if reason == DiscardReason::Unassigned {
            reason = DiscardReason::Withdrawn;
        }
        if !assignment.began_after(sent) {
            reason = DiscardReason::NoListener;
            let is_listening = listening
                .iter()
                .any(|(app, only)| *app == assignment.app && only.is_none_or(|only| only == chat));
            if is_listening {
                recipients.push(assignment);
            }
        }
    }
    (recipients, reason)
}

/// What a message is judged by, besides what it says.
struct Rules<'a> {
    /// Our account, under which what is kept of members is found.
    ours: AccountId,
    limit: u32,
    shares: Shares<'a>,
    listening: &'a [(Name, Option<ChatId>)],
    /// Those among them that are given what their owner wrote.
    listening_to_owner: &'a [(Name, Option<ChatId>)],
    memberships: &'a Memberships,
    now: Moment,
}

/// Counts a message that is not saved, for the apps that have its chat.
fn count(
    change: &mut LinkChange<'_, '_>,
    routes: &Routes,
    chat: ChatId,
    reason: DiscardReason,
    at: SystemTime,
) -> Result<(), StepFailure> {
    let apps: Vec<_> = routes
        .assignments
        .iter()
        .filter(|route| route.chat == chat)
        .map(|route| &route.app)
        .collect();
    change.count_discard(reason, &apps, at).map_err(unsaved)
}

/// The approved group a text was written in, when the sender may be heard through it. Otherwise
/// the message is counted or has to wait, as `placed` then says.
fn group_heard(
    change: &mut LinkChange<'_, '_>,
    heard: &Heard,
    rules: &Rules<'_>,
    id: GroupId,
    revision: u32,
    placed: &mut Placed,
) -> Result<Option<Group>, StepFailure> {
    let Some(group) = change.group(id).map_err(unsaved)? else {
        return Ok(None);
    };
    let sender = heard.from.sender.account;
    let confirmation = rules.memberships.of(id);
    let reason = match hearing(
        &group,
        &confirmation,
        sender,
        rules.ours,
        revision,
        rules.now,
    ) {
        Hearing::Member => return Ok(Some(group)),
        Hearing::Outsider => DiscardReason::NotAMember,
        Hearing::Unconfirmed if may_still_wait(heard.arrived, rules.now.now) => {
            *placed = Placed::Unconfirmed(id);
            return Err(StepFailure::Records(RecordsFailure));
        }
        Hearing::Unconfirmed => DiscardReason::MembershipUnconfirmed,
    };
    count(
        change,
        rules.shares.routes,
        id.chat(),
        reason,
        heard.arrived,
    )?;
    Ok(None)
}

/// The approved group a message may be heard in. `None` when it is to go no further, and what
/// that calls for has been counted or noted in `placed`.
fn group_of_message(
    change: &mut LinkChange<'_, '_>,
    heard: &Heard,
    rules: &Rules<'_>,
    context: GroupContext,
    says_something: bool,
    placed: &mut Placed,
) -> Result<Option<Group>, StepFailure> {
    let id = group_id(context.key);
    if change.group(id).map_err(unsaved)?.is_some() {
        return if says_something {
            group_heard(change, heard, rules, id, context.revision, placed)
        } else {
            Ok(None)
        };
    }
    if !matches!(heard.correspondent, Correspondent::Member(_)) {
        change
            .note_pending_group(id, context.key, rules.now.now)
            .map_err(unsaved)?;
    }
    // What the owner writes to a chat that is not approved is not even counted.
    if says_something && !matches!(heard.correspondent, Correspondent::OurDevice(_)) {
        let reason = DiscardReason::GroupNotApproved;
        change
            .count_discard(reason, &[], heard.arrived)
            .map_err(unsaved)?;
    }
    Ok(None)
}

/// Saves a text for each app that has its chat and is listening, or counts why none gets it.
/// Says whether it was saved.
fn save_for_apps(
    change: &mut LinkChange<'_, '_>,
    heard: &Heard,
    rules: &Rules<'_>,
    (chat, approval, written): (ChatId, ApprovalId, Option<u64>),
    text: TextMessage,
    placed: &mut Placed,
) -> Result<bool, StepFailure> {
    let sent = heard.server_milliseconds.and_then(time_of);
    let shares = rules.shares;
    let listening = match heard.correspondent {
        Correspondent::OurDevice(_) => rules.listening_to_owner,
        Correspondent::Contact(_) | Correspondent::Member(_) => rules.listening,
    };
    let (recipients, reason) = recipients_for(shares.routes, chat, sent, listening);
    let Some((first, others)) = recipients.split_first() else {
        change
            .count_discard(reason, &[], heard.arrived)
            .map_err(unsaved)?;
        return Ok(false);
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
            chat,
            assignment: Some(assignment.id),
            bytes: u64::try_from(bytes).map_err(unsaved)?,
        });
    }
    *placed = Placed::Saved(
        recipients
            .iter()
            .filter(|assignment| shares.have_room(&assignment.app, &waiting, MAXIMUM_TEXT_BYTES))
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
    let event = IncomingEvent {
        id: EventId::from_bytes(random_bytes().map_err(unsaved)?),
        server_id: heard.server_id,
        sender: heard.from.sender.account,
        chat,
        approval,
        assignment: Some(first.id),
        sent_at: written.and_then(time_of),
        received_at: heard.arrived,
        text,
    };
    change
        .save_for_listeners(&event, &copies)
        .map_err(unsaved)?;
    Ok(true)
}

/// Saves what a message that was read amounts to.
fn save(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    heard: &Heard,
    rules: &Rules<'_>,
    placed: &mut Placed,
) -> Result<(), StepFailure> {
    let Reading {
        mut meaning,
        group: context,
        sender_key,
        sent_copy,
    } = reading_of(change, us, heard)?;
    keep_keys(change, rules.ours, heard, sender_key.as_deref())?;
    let sender = heard.from.sender.account;
    let is_own = matches!(heard.correspondent, Correspondent::OurDevice(_));
    let written_to = sent_copy.and_then(|copy| copy.to);
    learn_timer(change, &meaning, written_to.unwrap_or(sender)).map_err(unsaved)?;
    // Housekeeping is nothing to count or to deliver.
    let says_something = matches!(meaning, Meaning::Text { .. } | Meaning::Discard { .. });
    let group = match context {
        None => None,
        Some(context) => {
            let found = group_of_message(change, heard, rules, context, says_something, placed)?;
            // Without one the message goes no further.
            let Some(group) = found else {
                return Ok(());
            };
            Some(group)
        }
    };
    let has_timer = group
        .as_ref()
        .is_some_and(|group| group.membership.timer_seconds > 0);
    if has_timer && matches!(meaning, Meaning::Text { .. }) {
        meaning = Meaning::Discard {
            reason: DiscardReason::Disappearing,
            timer: None,
        };
    }
    let (chat, approval) = match (&group, &heard.correspondent) {
        (Some(group), _) => (group.id.chat(), Some(group.approval)),
        (None, Correspondent::Contact(contact)) => (ChatId::from(sender), Some(contact.approval)),
        // Being a member of a group gives no direct chat.
        (None, Correspondent::Member(_))
            if says_something && matches!(heard.from.form, Form::Session(_)) =>
        {
            let reason = DiscardReason::NotAContact;
            return change
                .count_discard(reason, &[], heard.arrived)
                .map_err(unsaved);
        }
        // The owner's words are for an app only in a chat with an approved contact.
        (None, Correspondent::OurDevice(_)) => {
            let contact = match written_to {
                Some(account) => change.contact(account).map_err(unsaved)?,
                None => None,
            };
            let Some(contact) = contact else {
                // The own chat is offered for approval once something is written in it.
                if written_to == Some(rules.ours) && says_something {
                    change
                        .note_pending(rules.ours, rules.now.now)
                        .map_err(unsaved)?;
                }
                return Ok(());
            };
            let chat = ChatId::from(contact.account);
            if change
                .is_suspended(rules.ours, contact.account)
                .map_err(unsaved)?
            {
                return if says_something {
                    let reason = DiscardReason::Withdrawn;
                    count(change, rules.shares.routes, chat, reason, heard.arrived)
                } else {
                    Ok(())
                };
            }
            (chat, Some(contact.approval))
        }
        (None, Correspondent::Member(_)) => (ChatId::from(sender), None),
    };
    let accepted = change.accepted_times(sender).map_err(unsaved)?;
    let admission = match meaning {
        // The owner's own texts neither count toward the limit nor are held to it.
        Meaning::Text { text, .. } if is_own => Admission::Save(text, Vec::new()),
        meaning => admit(meaning, &accepted, heard.arrived, rules.limit),
    };
    match admission {
        Admission::Save(text, times) => {
            // Only a contact or a member can be given an approval.
            let Some(approval) = approval else {
                return Ok(());
            };
            let written = sent_copy.map_or(heard.sent_milliseconds, |copy| copy.milliseconds);
            let kept = (chat, approval, written);
            // Only what an app is given counts against its sender's allowance.
            if save_for_apps(change, heard, rules, kept, text, placed)? && !is_own {
                change
                    .save_accepted_times(sender, &times)
                    .map_err(unsaved)?;
            }
            Ok(())
        }
        Admission::Discard(reason) => {
            count(change, rules.shares.routes, chat, reason, heard.arrived)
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
        let (ours, our_device) = (active.credentials.account, active.credentials.device);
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
            // What sig-comm itself sent is nothing new, whoever hands it back.
            Origin::Message(from) if from.sender.account == ours && from.device == our_device => {
                return Ok(true);
            }
            Origin::Unidentified => return self.discard(DiscardReason::Unreadable, arrived),
            Origin::Message(from) => from,
        };
        let sender = from.sender.account;
        let correspondent = if sender == ours {
            let Some(identity) = public_identity(&key) else {
                return Ok(false);
            };
            Correspondent::OurDevice(identity)
        } else if let Some(contact) = store.contact(link, sender)? {
            let is_suspended = store.is_suspended(ours, sender)?;
            match standing(&contact, is_suspended, from.sender.identity) {
                Standing::Trusted => Correspondent::Contact(contact),
                Standing::Suspended => {
                    let reason = DiscardReason::Withdrawn;
                    return self.refuse(link, delivery.server_id, reason, arrived);
                }
                Standing::Changed(seen) => {
                    return self.refuse_changed(
                        link,
                        ours,
                        sender,
                        seen,
                        delivery.server_id,
                        arrived,
                    );
                }
            }
        } else {
            match self.gate(link, ours, from.sender, arrived)? {
                Gate::Member(identity) => Correspondent::Member(identity),
                Gate::Stranger => {
                    let number = from.phone_number;
                    return self.note_stranger(link, sender, number, delivery.server_id);
                }
                Gate::Wait => return Ok(false),
                Gate::Refused(reason) => {
                    return self.refuse(link, delivery.server_id, reason, arrived);
                }
                Gate::Changed(seen) => {
                    return self.refuse_changed(
                        link,
                        ours,
                        sender,
                        seen,
                        delivery.server_id,
                        arrived,
                    );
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

    /// Whether someone who is no contact may be heard through a group. Nobody else is decrypted.
    fn gate(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        sender: Sender,
        arrived: SystemTime,
    ) -> Result<Gate, StoreError> {
        let now = self.moment();
        let Operation::Running { store, .. } = &self.operation else {
            return Ok(Gate::Wait);
        };
        let mut groups = store.groups(link)?;
        groups.retain(|group| !group.has_left);
        let account = sender.account;
        let is_listed = groups.iter().any(|group| group.membership.has(account));
        // Someone in no list may have joined since Signal was last asked, in any of the groups.
        groups.retain(|group| !is_listed || group.membership.has(account));
        if is_listed {
            let is_confirmed = groups
                .iter()
                .any(|group| self.memberships.of(group.id).holds(now));
            if let Some(judged) = listed_gate(store, ours, sender, is_confirmed)? {
                return Ok(judged);
            }
        }
        let is_awaited =
            may_still_wait(arrived, now.now) && self.ask_about(&groups, is_listed, now);
        Ok(if is_awaited {
            Gate::Wait
        } else if is_listed {
            Gate::Refused(DiscardReason::MembershipUnconfirmed)
        } else {
            Gate::Stranger
        })
    }

    /// Has Signal asked about each group that is not confirmed, and says whether an answer that
    /// could let the sender in is to come.
    fn ask_about(&mut self, groups: &[Group], is_listed: bool, now: Moment) -> bool {
        let pause = if is_listed {
            GROUP_ASKING_PAUSE
        } else {
            GROUP_ASKING_PAUSE_FOR_STRANGERS
        };
        let mut is_awaited = false;
        for group in groups {
            if !self.memberships.of(group.id).holds(now) {
                self.memberships.want(group.id, now, pause);
                is_awaited |= is_listed || self.memberships.is_awaited(group.id);
            }
        }
        is_awaited
    }

    /// Every connected app, with its one chat when it asked for only one.
    fn listening(&self) -> Vec<(Name, Option<ChatId>)> {
        let directory = self.directory.borrow();
        self.listeners
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .filter(|session| session.is_in(&directory))
            .map(|session| (session.app.clone(), session.chat.map(|(only, _)| only)))
            .collect()
    }

    /// Changes the session and keeps what the message amounts to in one step, or neither.
    fn read_and_save(&mut self, address: Address, heard: &Heard) -> Result<bool, StoreError> {
        let listening = self.listening();
        let now = self.moment();
        let mut placed = Placed::NotForAnApp;
        let Self {
            operation,
            routes,
            memberships,
            ..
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
        let listening_to_owner: Vec<_> = listening
            .iter()
            .filter(|(app, _)| settings.gives_own_messages(app))
            .cloned()
            .collect();
        let rules = Rules {
            ours: active.credentials.account,
            limit: settings.sender_messages_per_minute(),
            shares: Shares::new(routes, settings),
            listening: &listening,
            listening_to_owner: &listening_to_owner,
            memberships,
            now,
        };
        let taken = store.take_in(link, |change| {
            match us {
                Some(us) => save(change, us, heard, &rules, &mut placed)?,
                None => change
                    .count_discard(DiscardReason::Unreadable, &[], heard.arrived)
                    .map_err(unsaved)?,
            }
            change
                .remember(heard.server_id, heard.arrived)
                .map_err(unsaved)
        })?;
        self.follow_up(placed, taken.is_ok(), now);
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

    /// What is left to do for a message once what it amounts to is saved, or was not.
    fn follow_up(&mut self, placed: Placed, is_saved: bool, now: Moment) {
        match placed {
            Placed::NoRoom(app) => self.note_queue(app, true),
            Placed::Saved(spare) if is_saved => {
                self.delivery_changes.send_replace(());
                for app in spare {
                    self.note_queue(app, false);
                }
            }
            Placed::Unconfirmed(group) => {
                self.memberships.want(group, now, GROUP_ASKING_PAUSE);
            }
            Placed::Saved(_) | Placed::NotForAnApp => {}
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
        let chat = ChatId::from(heard.from.sender.account);
        let apps: Vec<_> = self
            .routes
            .assignments
            .iter()
            .filter(|route| route.chat == chat)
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

    /// Discards what may not be read, and remembers the delivery so that trusting its sender
    /// later does not bring it back.
    fn refuse(
        &mut self,
        link: LinkNumber,
        id: ServerId,
        reason: DiscardReason,
        at: SystemTime,
    ) -> Result<bool, StoreError> {
        self.discard(reason, at)?;
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(false);
        };
        store.remember_discarded(link, id, at)?;
        Ok(true)
    }

    /// Suspends a sender who shows another identity than before, and refuses the message.
    fn refuse_changed(
        &mut self,
        link: LinkNumber,
        ours: AccountId,
        sender: AccountId,
        seen: Identity,
        id: ServerId,
        at: SystemTime,
    ) -> Result<bool, StoreError> {
        // Until the suspension is saved, the message waits.
        if !self.deny(ours, sender, seen) {
            return Ok(false);
        }
        self.refuse(link, id, DiscardReason::Withdrawn, at)
    }

    /// Lists the sender, unless too many strangers were listed lately, and remembers the
    /// delivery either way so that approving them later does not bring it back.
    fn note_stranger(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        phone_number: Option<PhoneNumber>,
        id: ServerId,
    ) -> Result<bool, StoreError> {
        let is_looked_at = self.stranger_checks.take(self.clock.awake());
        let now = self.clock.now();
        let Operation::Running { store, .. } = &mut self.operation else {
            return Ok(false);
        };
        // Listed first, so that a stop in between lists them again rather than not at all.
        if is_looked_at {
            match store.note_pending(link, account, phone_number, now) {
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
