//! What is sent next, and what becomes of Signal's answer. A part is saved as attempting, in one
//! change with the session steps that encrypted it, before it goes to Signal. An attempt whose
//! answer can no longer be had is never made again.
//!
//! The change that records that a part was accepted also saves the copy for our other devices,
//! which is tried once. Nothing that happens to a copy changes what became of the part.

use std::fmt;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::DeviceId;
use sig_comm_core::assignment::AppBinding;
use sig_comm_core::assignment::Routes;
use sig_comm_core::chat_id::ChatId;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::formatting::Part;
use sig_comm_core::group::{Group, GroupId, GroupKey};
use sig_comm_core::health::Warning;
use sig_comm_core::host::{Account, HostSystem};
use sig_comm_core::key_supply::DeviceBundle;
use sig_comm_core::limits::{CONFIRMATION_LIFETIME, DEFAULT_SEND_LIFETIME};
use sig_comm_core::link::{AccountId, LinkNumber, Moment};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::protocol_error::StepFailure;
use sig_comm_core::protocol_records::{
    OurIdentity, PeerDevice, ProtocolRecords, RecordKey, RecordsFailure,
};
use sig_comm_core::rate_limit::{counted, wait_for_room};
use sig_comm_core::repair::REPAIRS_PER_CONTACT_EACH_DAY;
use sig_comm_core::retry::{next_attempt, wait_after};
use sig_comm_core::send_permission::{
    ChatState, GroupChat, SendRefusal, reason_to_stop, reason_to_stop_group, refusal_to_accept,
    text_to_send,
};
use sig_comm_core::send_state::{FailureReason, PartState, SendId, SendPart, SyncCopy};
use sig_comm_core::signal_service::{GroupFailure, GroupState};
use sig_comm_core::submission::{DeviceLookupFailure, DeviceMessage, MessageKind, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::text_message::EventId;
use sig_comm_core::trust::{Contact, Identity};
use sig_comm_platform::random::random_bytes;
use sig_comm_signal::content::{
    GroupContext, PhoneLink, group_copy, group_text, outgoing_text, sent_copy,
};
use sig_comm_signal::identity::{phone_link, public_identity};
use sig_comm_signal::sessions::{
    Peer, Unwritten, Us, remote_registration_id, set_aside_expired, start_session, write_to_devices,
};
use sig_comm_signal::sync::copy_for_our_devices;
use sig_comm_store::{LinkChange, NewSend, PartOutcome, Store, StoreError};
use tokio::sync::oneshot;

use super::{DaemonState, Operation};
use crate::log_files::record;

pub enum SendCommand {
    /// App accounts with unfinished sends, for checking outside the state thread.
    Accounts {
        link: LinkNumber,
        reply: oneshot::Sender<Vec<AppBinding>>,
    },
    /// Accepts a text for the chat with a contact.
    Queue {
        chat: AccountId,
        text: String,
        reply: oneshot::Sender<Result<SendId, SendRefusal>>,
    },
    /// What to do now over the connection of `link`.
    Next {
        link: LinkNumber,
        accounts: Vec<(AppBinding, Option<bool>)>,
        reply: oneshot::Sender<SendStep>,
    },
    /// What Signal said about the devices of an account.
    Devices {
        link: LinkNumber,
        account: AccountId,
        looked_up: Result<Vec<DeviceBundle>, DeviceLookupFailure>,
    },
    /// Who Signal says is in the group of a part that is about to go out.
    GroupChecked {
        link: LinkNumber,
        check: GroupCheck,
        answer: Result<GroupState, GroupFailure>,
    },
    /// What Signal answered to a submission.
    Answered {
        link: LinkNumber,
        send: SendId,
        number: u16,
        answer: SubmissionAnswer,
    },
    /// What Signal answered to the submission of a part's copy.
    Copied {
        link: LinkNumber,
        send: SendId,
        number: u16,
        answer: SubmissionAnswer,
    },
    /// What Signal answered to a request to send again.
    AskedAgain {
        link: LinkNumber,
        contact: AccountId,
        answer: SubmissionAnswer,
    },
    /// The connection of this link is gone, and with it any answer still to come over it.
    Interrupted(LinkNumber),
}

/// Checks account identities outside the state thread.
pub fn check_send_accounts(
    host: &dyn HostSystem,
    apps: Vec<AppBinding>,
) -> Vec<(AppBinding, Option<bool>)> {
    apps.into_iter()
        .map(|app| {
            let found = match host.account_identity(app.user_id) {
                Some(identity) => Some(identity == app.identity),
                None => (host.account(app.user_id) == Account::Missing).then_some(false),
            };
            (app, found)
        })
        .collect()
}

/// A text is never shown.
impl fmt::Debug for SendCommand {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SendCommand(..)")
    }
}

#[derive(Debug)]
pub enum SendStep {
    /// The part is saved as attempting, so its answer is to be reported.
    Submit {
        send: SendId,
        number: u16,
        submission: Submission,
    },
    /// The copy is saved as handed over, so its answer is to be reported.
    Copy {
        send: SendId,
        number: u16,
        submission: Submission,
    },
    /// A request to a contact to send something again, which is made once.
    AskAgain(Submission),
    /// The devices of this account are needed first.
    LookUp(AccountId),
    /// Who is in this group is asked right before an attempt at a part to it.
    CheckGroup(GroupCheck),
    /// Nothing until this much time has passed or something is queued.
    Wait(Duration),
}

/// What to ask Signal before an attempt at a part to a group.
#[derive(Debug, Clone, Copy)]
pub struct GroupCheck {
    send: SendId,
    number: u16,
    group: GroupId,
    pub ours: AccountId,
    pub key: GroupKey,
}

/// The attempt at a part to a group that is under way.
#[derive(Debug, Clone, Copy)]
pub(super) struct GroupAttempt {
    send: SendId,
    number: u16,
    /// When Signal was asked who is in the group.
    checked: Moment,
    /// Whether it counts towards the pace already, which it does from its first member on.
    is_counted: bool,
}

impl GroupAttempt {
    fn is_at(&self, part: &SendPart) -> bool {
        (self.send, self.number) == (part.send.id, part.number)
    }
}

/// The message a part to a group is, and whom our copy of it names.
fn group_context(group: &Group) -> GroupContext {
    GroupContext {
        key: group.key,
        revision: group.membership.version,
    }
}

const UNTIL_SOMETHING_CHANGES: SendStep = SendStep::Wait(Duration::MAX);

/// The data could not be read or written.
struct NotSaved;

impl From<StoreError> for NotSaved {
    fn from(_error: StoreError) -> Self {
        Self
    }
}

impl From<RecordsFailure> for NotSaved {
    fn from(_failure: RecordsFailure) -> Self {
        Self
    }
}

/// What a contact is still to be asked to send again. It is kept while the daemon runs.
pub(super) struct ResendRequest {
    link: LinkNumber,
    contact: AccountId,
    content: Vec<u8>,
}

/// The same request for every device of the contact, which the one that sent the message knows as
/// its own. `None` when one of them has no session to take its registration from.
fn request_to_each_device(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    request: &ResendRequest,
) -> Result<Option<Vec<DeviceMessage>>, RecordsFailure> {
    let account = request.contact;
    let mut messages = Vec::new();
    for device in change.session_devices(us.identity, account)? {
        let peer = PeerDevice { account, device };
        let Ok(Some(registration_id)) = remote_registration_id(change, us.identity, peer) else {
            return Ok(None);
        };
        messages.push(DeviceMessage {
            device,
            registration_id,
            kind: MessageKind::Unencrypted,
            content: request.content.clone(),
        });
    }
    Ok((!messages.is_empty()).then_some(messages))
}

/// Why nothing could be written to the devices of an account.
enum Unready {
    /// There is no session with any of them.
    NoSession,
    /// The session with this one cannot be written in.
    Unusable(DeviceId),
    /// The data could not be read or written, or has no room.
    Data,
}

impl From<StoreError> for Unready {
    fn from(_error: StoreError) -> Self {
        Self::Data
    }
}

impl From<RecordsFailure> for Unready {
    fn from(_failure: RecordsFailure) -> Self {
        Self::Data
    }
}

impl From<Unwritten> for Unready {
    fn from(unwritten: Unwritten) -> Self {
        match unwritten {
            Unwritten::NoSession => Self::NoSession,
            Unwritten::Unusable(device) => Self::Unusable(device),
            Unwritten::Records => Self::Data,
        }
    }
}

/// The link whose sends are being worked, and who we are on it.
#[derive(Clone, Copy)]
pub(super) struct SendingLink {
    link: LinkNumber,
    us: Us,
    phone_identity: AccountId,
}

impl SendingLink {
    /// Our own account.
    pub(super) const fn account(self) -> AccountId {
        self.us.account
    }
}

/// What is known of a chat.
pub(super) struct Chat {
    pub(super) contact: Option<Contact>,
    is_suspended: bool,
    timer: Option<ChatTimer>,
}

impl Chat {
    pub(super) fn read(
        store: &Store,
        from: SendingLink,
        account: AccountId,
    ) -> Result<Self, StoreError> {
        Ok(Self {
            contact: store.contact(from.link, account)?,
            is_suspended: store.is_suspended(from.us.account, account)?,
            timer: store.chat_timer(from.link, account)?,
        })
    }

    pub(super) const fn state(&self) -> ChatState<'_> {
        ChatState {
            contact: self.contact.as_ref(),
            is_suspended: self.is_suspended,
            timer: self.timer,
        }
    }
}

/// Ends the sends that are out of time or whose chat may no longer be written to.
fn end_what_may_not_go(
    store: &mut Store,
    from: SendingLink,
    routes: &Routes,
    now: SystemTime,
    without_their_account: &[SendId],
) -> Result<(), NotSaved> {
    // A wait may have outlasted a copy, which nothing else would notice while connected.
    store.expire_copies(from.link, now)?;
    let mut chats: Vec<(AccountId, Chat)> = Vec::new();
    let mut stopped = Vec::new();
    for part in store.unfinished_parts(from.link)? {
        let reason = if without_their_account.contains(&part.send.id) {
            Some(FailureReason::AccessRemoved)
        } else if part.members.is_empty() {
            let account = part.send.chat.contact();
            if !chats.iter().any(|(known, _)| *known == account) {
                chats.push((account, Chat::read(store, from, account)?));
            }
            chats
                .iter()
                .find(|(known, _)| *known == account)
                .and_then(|(_, chat)| reason_to_stop(&part.send, chat.state(), now))
        } else {
            let group = store.group_in_chat(from.link, part.send.chat)?;
            let is_suspended = match &group {
                Some(group) => store.has_suspended_member(from.us.account, group)?,
                None => false,
            };
            let chat = group.as_ref().map(|group| GroupChat {
                group,
                is_suspended,
            });
            reason_to_stop_group(&part.send, chat, now)
        };
        if let Some(reason) = reason {
            stopped.push((part.send.id, reason));
        }
    }
    store.end_sends(from.link, |send| {
        let found = stopped.iter().find(|(id, _)| *id == send.id);
        found.map(|&(_, reason)| reason)
    })?;
    // The chat may have moved while its part was with Signal.
    store.stop_unrouted_sends(from.link, routes)?;
    Ok(())
}

/// Whether `account` is in an approved group that the account is still in.
fn is_member(store: &Store, from: SendingLink, account: AccountId) -> Result<bool, StoreError> {
    Ok(store
        .groups(from.link)?
        .iter()
        .any(|group| !group.has_left && group.membership.has(account)))
}

/// The parts that come next in their chats and are due, oldest first, or how long until one is.
fn due(parts: &[SendPart], now: SystemTime) -> Result<Vec<&SendPart>, Duration> {
    let mut chats = Vec::new();
    let mut ready = Vec::new();
    let mut soonest = Duration::MAX;
    for part in parts
        .iter()
        .filter(|part| part.state != PartState::Accepted)
    {
        if chats.contains(&part.send.chat) {
            continue;
        }
        chats.push(part.send.chat);
        if part.state != PartState::Waiting {
            continue;
        }
        match part.next_attempt.duration_since(now) {
            Ok(wait) if !wait.is_zero() => soonest = soonest.min(wait),
            _ => ready.push(part),
        }
    }
    if ready.is_empty() {
        Err(soonest)
    } else {
        Ok(ready)
    }
}

/// The signature that ties our two identities together, for a contact who writes to the phone
/// number's.
fn vouching_for(
    records: &dyn ProtocolRecords,
    phone_identity: AccountId,
    chat: AccountId,
) -> Result<Option<PhoneLink>, Unready> {
    if records
        .record(RecordKey::WritesToPhoneNumber(chat))?
        .is_none()
    {
        return Ok(None);
    }
    phone_link(records, phone_identity)
        .map(Some)
        .map_err(|_cause| Unready::Data)
}

/// Marks the part as attempting and writes it in the session with every device of its chat.
fn prepare_submission(
    change: &mut LinkChange<'_, '_>,
    from: SendingLink,
    contact: &Contact,
    part: &SendPart,
    timer_version: u32,
    now: SystemTime,
) -> Result<Submission, Unready> {
    let chat = part.send.chat.contact();
    if !change.hand_over(part.send.id, part.number)? {
        return Err(Unready::Data);
    }
    change.note_attempt(now)?;
    change.spend_allowed_attempt()?;
    let quoted = change.quoted_by(part.send.id)?;
    // What the owner writes to themselves is the copy of a sent message, for their other devices.
    let messages = if chat == from.us.account {
        let content = sent_copy(
            chat,
            part.text.as_str(),
            &part.styles,
            part.sent_milliseconds,
            timer_version,
            quoted,
        );
        copy_for_our_devices(change, from.us, &content, now)?
    } else {
        let link = vouching_for(change, from.phone_identity, chat)?;
        let content = outgoing_text(
            part.text.as_str(),
            &part.styles,
            part.sent_milliseconds,
            timer_version,
            quoted,
            link.as_ref(),
        );
        write_to_devices(change, from.us, chat, contact.identity, &content, now)?
    };
    Ok(Submission {
        destination: chat,
        sent_milliseconds: part.sent_milliseconds,
        messages,
    })
}

/// Starts a session with each listed device that has none that fits, and forgets the sessions with
/// devices that are not listed.
fn sessions_with(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    account: AccountId,
    identity: Identity,
    bundles: &[DeviceBundle],
    now: SystemTime,
) -> Result<(), Unready> {
    let session = |device| RecordKey::Session(us.identity, PeerDevice { account, device });
    for known in change.session_devices(us.identity, account)? {
        if !bundles.iter().any(|bundle| bundle.device == known) {
            change.remove(session(known))?;
        }
    }
    for bundle in bundles {
        let device = bundle.device;
        let peer = Peer {
            device: PeerDevice { account, device },
            identity,
        };
        match remote_registration_id(change, us.identity, peer.device) {
            Ok(Some(registration)) if registration == bundle.registration_id => continue,
            Ok(_) => {}
            Err(StepFailure::Records(failure)) => return Err(failure.into()),
            // A session that cannot be read gives way to a new one.
            Err(StepFailure::Protocol(_)) => change.remove(session(device))?,
        }
        start_session(change, us, peer, bundle, now).map_err(|failure| match failure {
            StepFailure::Records(_) => Unready::Data,
            StepFailure::Protocol(_) => Unready::Unusable(device),
        })?;
    }
    Ok(())
}

/// Marks the member's turn as under way and writes the part in the session with their devices.
fn prepare_member(
    change: &mut LinkChange<'_, '_>,
    from: SendingLink,
    member: (AccountId, Identity),
    part: &SendPart,
    group: &Group,
    attempt: GroupAttempt,
    now: SystemTime,
) -> Result<Submission, Unready> {
    let (account, identity) = member;
    let is_new_attempt = !attempt.is_counted;
    if !change.hand_over_member(part.send.id, part.number, account, is_new_attempt)? {
        return Err(Unready::Data);
    }
    // A part to a group counts as one attempt, however many members it has.
    if is_new_attempt {
        change.note_attempt(now)?;
        change.spend_allowed_attempt()?;
    }
    let link = vouching_for(change, from.phone_identity, account)?;
    let content = group_text(
        part.text.as_str(),
        &part.styles,
        part.sent_milliseconds,
        change.quoted_by(part.send.id)?,
        link.as_ref(),
        group_context(group),
    );
    let messages = write_to_devices(change, from.us, account, identity, &content, now)?;
    Ok(Submission {
        destination: account,
        sent_milliseconds: part.sent_milliseconds,
        messages,
    })
}

/// Who has this part, the one just accepted among them.
fn reached(part: &SendPart) -> Vec<AccountId> {
    part.members
        .iter()
        .filter(|member| matches!(member.state, PartState::Accepted | PartState::Attempting))
        .map(|member| member.account)
        .collect()
}

/// Whether nobody waits for their turn at this part to a group.
fn is_last_turn(part: &SendPart) -> bool {
    !part
        .members
        .iter()
        .any(|member| member.state == PartState::Waiting)
}

/// Saves the copy of an accepted part for our other devices.
fn keep_copy(
    change: &mut LinkChange<'_, '_>,
    us: Us,
    part: &SendPart,
    group: Option<(&Group, &[AccountId])>,
    timer_version: u32,
    now: SystemTime,
) -> Result<(), Unready> {
    let quoted = change.quoted_by(part.send.id)?;
    let content = match group {
        Some((group, reached)) => group_copy(
            reached,
            part.text.as_str(),
            &part.styles,
            part.sent_milliseconds,
            quoted,
            group_context(group),
        ),
        None => sent_copy(
            part.send.chat.contact(),
            part.text.as_str(),
            &part.styles,
            part.sent_milliseconds,
            timer_version,
            quoted,
        ),
    };
    let copy = SyncCopy {
        send: part.send.id,
        number: part.number,
        sent_milliseconds: part.sent_milliseconds,
        expires: part.send.expires,
        messages: copy_for_our_devices(change, us, &content, now)?,
    };
    if change.save_copy(&copy)? {
        Ok(())
    } else {
        Err(Unready::Data)
    }
}

/// Records that Signal accepted the part, together with its copy. A copy that cannot be made is
/// counted instead, and the part is recorded all the same. A part to a group is copied once, when
/// its last member has had their turn.
fn save_accepted(
    store: &mut Store,
    from: SendingLink,
    part: &SendPart,
    version: u32,
    now: SystemTime,
) -> Result<Option<Unready>, NotSaved> {
    let settle = |change: &mut LinkChange<'_, '_>| {
        change.settle(part.send.id, part.number, PartOutcome::Accepted)
    };
    let group = if part.members.is_empty() {
        None
    } else {
        store.group_in_chat(from.link, part.send.chat)?
    };
    // A note to oneself was its own copy.
    let is_copied = part.send.chat != ChatId::from(from.us.account);
    if !is_copied || (!part.members.is_empty() && (!is_last_turn(part) || group.is_none())) {
        store.attempt(from.link, |change| -> Result<(), NotSaved> {
            settle(change)?;
            Ok(())
        })??;
        return Ok(None);
    }
    let reached = reached(part);
    let with_copy = store.attempt(from.link, |change| {
        settle(change)?;
        let group = group.as_ref().map(|group| (group, reached.as_slice()));
        keep_copy(change, from.us, part, group, version, now)
    });
    let failure = match with_copy {
        Ok(Ok(())) => return Ok(None),
        Ok(Err(failure)) => failure,
        Err(_cause) => Unready::Data,
    };
    store.attempt(from.link, |change| -> Result<(), NotSaved> {
        settle(change)?;
        change.count_sync_failure()?;
        Ok(())
    })??;
    record(LogEvent::SyncFailed);
    Ok(Some(failure))
}

/// Marks the copy as handed over and gives what is to be submitted.
fn hand_over_copy(
    store: &mut Store,
    from: SendingLink,
    copy: SyncCopy,
) -> Result<SendStep, NotSaved> {
    store.attempt(from.link, |change| {
        change.hand_over_copy(copy.send, copy.number)
    })??;
    Ok(SendStep::Copy {
        send: copy.send,
        number: copy.number,
        submission: Submission {
            destination: from.us.account,
            sent_milliseconds: copy.sent_milliseconds,
            messages: copy.messages,
        },
    })
}

/// Signal may ask for a wait, or a verification, in answer to whatever is submitted.
fn heed(
    store: &mut Store,
    link: LinkNumber,
    answer: &SubmissionAnswer,
    now: SystemTime,
) -> Result<Option<Duration>, NotSaved> {
    match answer {
        SubmissionAnswer::WaitRequested(length) => {
            hold_for(store, *length, now)?;
            Ok(Some(*length))
        }
        SubmissionAnswer::Challenged(length) => {
            // It holds every chat, and the one attempt the administrator may allow.
            if let Some(length) = length {
                hold_for(store, *length, now)?;
            }
            hold_for_verification(store, link)?;
            Ok(*length)
        }
        _ => Ok(None),
    }
}

/// Removes the sessions with the devices of `account` that `answer` shows to be out of date.
fn forget_outdated(
    change: &mut LinkChange<'_, '_>,
    account: AccountId,
    answer: &SubmissionAnswer,
) -> Result<(), RecordsFailure> {
    answer
        .outdated_devices()
        .into_iter()
        .try_for_each(|device| {
            let peer = PeerDevice { account, device };
            change.remove(RecordKey::Session(OurIdentity::Account, peer))
        })
}

/// Puts off what comes next in the chat, as after an attempt.
fn put_off(
    store: &mut Store,
    link: LinkNumber,
    chat: ChatId,
    now: SystemTime,
) -> Result<(), NotSaved> {
    let parts = store.unfinished_parts(link)?;
    let Some(part) = parts
        .iter()
        .find(|part| part.send.chat == chat && part.state == PartState::Waiting)
    else {
        return Ok(());
    };
    let until = next_attempt(now, part.attempts.saturating_add(1), None);
    store.attempt(link, |change| {
        change.postpone(part.send.id, part.number, until)
    })??;
    Ok(())
}

/// Nothing is sent until the wait Signal asked for is over.
fn hold_for(store: &mut Store, length: Duration, now: SystemTime) -> Result<(), NotSaved> {
    let mut hold = store.send_hold()?;
    hold.until = hold.until.max(now.checked_add(length));
    store.save_send_hold(hold)?;
    record(LogEvent::SendDelayed(length));
    Ok(())
}

fn hold_for_verification(store: &mut Store, link: LinkNumber) -> Result<(), NotSaved> {
    let mut hold = store.send_hold()?;
    hold.challenged = Some(link);
    store.save_send_hold(hold)?;
    record(LogEvent::SendChallenged);
    Ok(())
}

/// Signal took a part, so it no longer asks for a verification.
fn end_verification(store: &mut Store, link: LinkNumber) -> Result<(), NotSaved> {
    let mut hold = store.send_hold()?;
    if hold.challenged == Some(link) {
        hold.challenged = None;
        hold.is_attempt_allowed = false;
        store.save_send_hold(hold)?;
    }
    Ok(())
}

/// Saves what Signal's answer means for a part it did not accept.
fn save_refusal(
    store: &mut Store,
    link: LinkNumber,
    part: &SendPart,
    answer: &SubmissionAnswer,
    now: SystemTime,
) -> Result<(), NotSaved> {
    // Of a part to a group, the answer is about the one member it was with.
    let chat = part
        .members
        .iter()
        .find(|member| member.state == PartState::Attempting)
        .map_or_else(|| part.send.chat.contact(), |member| member.account);
    let asked = heed(store, link, answer, now)?;
    let outcome = match (answer.part_state(), answer.failure()) {
        (PartState::Waiting, _) => PartOutcome::TryAgain(next_attempt(now, part.attempts, asked)),
        (_, Some(reason)) => PartOutcome::Refused(reason),
        (_, None) => PartOutcome::InDoubt,
    };
    store.attempt(link, |change| -> Result<(), NotSaved> {
        forget_outdated(change, chat, answer)?;
        change.settle(part.send.id, part.number, outcome)?;
        Ok(())
    })??;
    if outcome == PartOutcome::Refused(FailureReason::AccountNotFound) {
        store.stop_chat_sends(link, chat.into(), FailureReason::AccountNotFound)?;
    }
    Ok(())
}

/// Copies a part to a group that some members have and nobody else will get, so that our other
/// devices show it too. `part` is as it stood before what ended it.
fn copy_partly_sent(
    store: &mut Store,
    from: SendingLink,
    part: &SendPart,
    now: SystemTime,
) -> Result<(), NotSaved> {
    let reached: Vec<AccountId> = part
        .members
        .iter()
        .filter(|member| member.state == PartState::Accepted)
        .map(|member| member.account)
        .collect();
    let group = store.group_in_chat(from.link, part.send.chat)?;
    let Some(group) = group.filter(|_| !reached.is_empty()) else {
        return Ok(());
    };
    let made = store.attempt(from.link, |change| {
        keep_copy(change, from.us, part, Some((&group, &reached)), 0, now)
    })?;
    if made.is_err() {
        record(LogEvent::SyncFailed);
    }
    Ok(())
}

impl DaemonState {
    pub(super) fn handle_send(&mut self, command: SendCommand) {
        let saved = match command {
            SendCommand::Accounts { link, reply } => {
                let apps = self
                    .current_link(link)
                    .and_then(|(store, _)| store.app_sends(link).ok())
                    .map_or_default(|asked| {
                        self.routes
                            .apps
                            .iter()
                            .filter(|app| asked.iter().any(|(_, scope)| *scope == app.scope))
                            .cloned()
                            .collect()
                    });
                let _nobody_waits = reply.send(apps);
                Ok(())
            }
            SendCommand::Queue { chat, text, reply } => {
                let _nobody_waits = reply.send(self.queue(chat, &text));
                Ok(())
            }
            SendCommand::Next {
                link,
                accounts,
                reply,
            } => {
                let step = self.next_step(link, &accounts);
                match reply.send(step) {
                    // Nobody will submit it.
                    Err(SendStep::Submit { send, number, .. }) => self.put_back(link, send, number),
                    Err(SendStep::Copy { send, number, .. }) => {
                        self.take_back_copy(link, send, number)
                    }
                    Err(SendStep::CheckGroup(check)) => {
                        self.memberships.forget_asking(check.group);
                        Ok(())
                    }
                    _ => Ok(()),
                }
            }
            SendCommand::Devices {
                link,
                account,
                looked_up,
            } => self.looked_up(link, account, looked_up),
            SendCommand::GroupChecked {
                link,
                check,
                answer,
            } => self.group_checked(link, &check, &answer),
            SendCommand::Answered {
                link,
                send,
                number,
                answer,
            } => self.answered(link, send, number, &answer),
            SendCommand::Copied {
                link,
                send,
                number,
                answer,
            } => self.copied(link, send, number, &answer),
            SendCommand::AskedAgain {
                link,
                contact,
                answer,
            } => self.asked_again(link, contact, &answer),
            SendCommand::Interrupted(link) => {
                self.current_link(link).map_or(Ok(()), |(store, _)| {
                    store.settle_interrupted(link).map_err(NotSaved::from)
                })
            }
        };
        if let Err(NotSaved) = saved {
            record(LogEvent::SendNotSaved);
            self.has_unsaved_sending = true;
        }
    }

    /// Whether Signal asks for a verification and no attempt has been allowed since.
    /// Ends what is left of `sends`, whose answer did not come while a change waited for it.
    /// Returns how many were stopped, and which of those Signal may have taken.
    pub(super) fn abandon_sends(&mut self, sends: &[SendId]) -> Option<(u64, Vec<SendId>)> {
        // Their results go to the apps once this change has had its say.
        for send in sends {
            let held = self.awaited_by_change.iter().position(|held| held == send);
            if let Some(held) = held {
                self.awaited_by_change.swap_remove(held);
            }
        }
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return None;
        };
        store.abandon_sends(link.number, sends).ok()
    }

    pub(super) fn is_held_for_verification(&self) -> bool {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return false;
        };
        store
            .send_hold()
            .is_ok_and(|hold| hold.challenged == Some(link.number) && !hold.is_attempt_allowed)
    }

    /// Lets the next part be attempted once in spite of the verification Signal asks for. False
    /// when nothing is held for it, or that cannot be saved.
    pub(super) fn allow_attempt(&mut self) -> bool {
        if !self.is_held_for_verification() {
            return false;
        }
        let Operation::Running { store, .. } = &mut self.operation else {
            return false;
        };
        let is_saved = store.send_hold().is_ok_and(|mut hold| {
            hold.is_attempt_allowed = true;
            store.save_send_hold(hold).is_ok()
        });
        if is_saved {
            self.send_changes.send_replace(());
        }
        is_saved
    }

    /// Set while Signal asks for a verification before it takes more.
    pub(super) fn send_warning(&self) -> Option<Warning> {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return None;
        };
        let challenged = store.send_hold().ok()?.challenged;
        (challenged == Some(link.number)).then_some(Warning::SendingChallenged)
    }

    /// Ends what is out of time, which is due whether or not Signal can be reached.
    pub(super) fn expire_sends(&mut self) {
        if !self.clock_watch.is_certain() {
            return;
        }
        let now = self.clock.now();
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return;
        };
        if store.expire_sends(link.number, now).is_err() {
            record(LogEvent::SendNotSaved);
        }
    }

    /// The data and our side of the link `link`, while it is the current one.
    pub(super) fn current_link(&mut self, link: LinkNumber) -> Option<(&mut Store, SendingLink)> {
        match &mut self.operation {
            Operation::Running {
                store,
                link: Some(active),
                ..
            } if active.number == link => {
                let from = SendingLink {
                    link,
                    us: Us {
                        identity: OurIdentity::Account,
                        account: active.credentials.account,
                        device: active.credentials.device,
                    },
                    phone_identity: active.phone_identity,
                };
                Some((store, from))
            }
            _ => None,
        }
    }

    /// The link whose sends may be accepted, whether or not one can go out now.
    pub(super) fn link_to_accept_for(&mut self) -> Option<LinkNumber> {
        self.save_denials();
        // While a suspension is unsaved or a relink is under way, what may be sent is not known.
        if !self.unsaved_denials.is_empty()
            || self.is_version_expired
            || self.attempts.is_registering()
        {
            return None;
        }
        match &self.operation {
            Operation::Running {
                link: Some(active), ..
            } if !active.is_removed => Some(active.number),
            _ => None,
        }
    }

    /// The link that may be sent over now: while the time is in doubt, nothing goes out.
    fn link_to_send_over(&mut self) -> Option<LinkNumber> {
        self.link_to_accept_for()
            .filter(|_| self.clock_watch.is_certain())
    }

    fn queue(&mut self, chat: AccountId, text: &str) -> Result<SendId, SendRefusal> {
        let link = self.link_to_send_over().ok_or(SendRefusal::Unavailable)?;
        let now = self.clock.now();
        let (store, from) = self.current_link(link).ok_or(SendRefusal::Unavailable)?;
        let known = Chat::read(store, from, chat).map_err(|_cause| SendRefusal::Unavailable)?;
        if let Some(refusal) = refusal_to_accept(known.state()) {
            return Err(refusal);
        }
        let contact = known.contact.ok_or(SendRefusal::DeniedChat)?;
        let part = Part::plain(text_to_send(text)?);
        let random = || random_bytes().map_err(|_cause| SendRefusal::Unavailable);
        let send = NewSend {
            id: SendId::from_bytes(random()?),
            event: EventId::from_bytes(random()?),
            approval: contact.approval,
            chat: chat.into(),
            expires: now
                .checked_add(DEFAULT_SEND_LIFETIME)
                .ok_or(SendRefusal::Unavailable)?,
            parts: std::slice::from_ref(&part),
            members: &[],
        };
        store
            .queue_send(link, &send, now)
            .map_err(|error| match error {
                StoreError::Full | StoreError::LimitReached(_) => SendRefusal::Capacity,
                _ => SendRefusal::Unavailable,
            })?;
        let id = send.id;
        self.send_changes.send_replace(());
        Ok(id)
    }

    fn next_step(&mut self, link: LinkNumber, accounts: &[(AppBinding, Option<bool>)]) -> SendStep {
        // What was asked for would be asked for again at once when its answer could not be saved.
        let has_just_failed = std::mem::take(&mut self.has_unsaved_sending);
        if has_just_failed || self.link_to_send_over() != Some(link) {
            return UNTIL_SOMETHING_CHANGES;
        }
        self.try_next_step(link, accounts).unwrap_or_else(|_| {
            record(LogEvent::SendNotSaved);
            UNTIL_SOMETHING_CHANGES
        })
    }

    /// The unfinished sends that may not go for want of the account that asked for them: those of
    /// an account that is gone, and those of one that cannot be checked now.
    fn sends_without_their_account(
        &mut self,
        link: LinkNumber,
        accounts: &[(AppBinding, Option<bool>)],
    ) -> Result<(Vec<SendId>, Vec<SendId>), NotSaved> {
        let (mut gone, mut unchecked) = (Vec::new(), Vec::new());
        let Some((store, _)) = self.current_link(link) else {
            return Ok((gone, unchecked));
        };
        let asked = store.app_sends(link)?;
        for app in &self.routes.apps {
            let sends: Vec<SendId> = asked
                .iter()
                .filter(|(_, scope)| *scope == app.scope)
                .map(|&(send, _)| send)
                .collect();
            if sends.is_empty() {
                continue;
            }
            match accounts
                .iter()
                .find(|(checked, _)| checked == app)
                .and_then(|(_, result)| *result)
            {
                Some(true) => {}
                Some(false) => gone.extend(sends),
                None => unchecked.extend(sends),
            }
        }
        Ok((gone, unchecked))
    }

    fn try_next_step(
        &mut self,
        link: LinkNumber,
        accounts: &[(AppBinding, Option<bool>)],
    ) -> Result<SendStep, NotSaved> {
        let now = self.clock.now();
        let routes = self.routes.clone();
        // Looked at before every part: an account can be removed or replaced at any time.
        let (gone, unchecked) = self.sends_without_their_account(link, accounts)?;
        let Some((store, from)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        // The next step is asked for only once the last answer was reported, so an attempt that
        // is still open here lost its answer to a save that failed.
        store.settle_interrupted(link)?;
        end_what_may_not_go(store, from, &routes, now, &gone)?;
        let hold = store.send_hold()?;
        // While Signal asks for a verification, only the one attempt the administrator allowed
        // goes out, and it is the next part.
        let is_challenged = hold.challenged == Some(link);
        if is_challenged && !hold.is_attempt_allowed {
            return Ok(UNTIL_SOMETHING_CHANGES);
        }
        let asked = hold.until.and_then(|until| until.duration_since(now).ok());
        if let Some(wait) = asked.filter(|wait| !wait.is_zero()) {
            return Ok(SendStep::Wait(wait));
        }
        if !is_challenged {
            if let Some(copy) = store.waiting_copies(link)?.into_iter().next() {
                return hand_over_copy(store, from, copy);
            }
            // Before the parts, so that a part does not come upon a session that was just set
            // aside.
            if let Some(step) = self.next_resend_request(link)? {
                return Ok(step);
            }
        }
        self.next_part(link, now, &unchecked)
    }

    /// The due part whose turn it is, once the pace allows one more attempt.
    fn next_part(
        &mut self,
        link: LinkNumber,
        now: SystemTime,
        unchecked: &[SendId],
    ) -> Result<SendStep, NotSaved> {
        let Some((store, _)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let groups = store.groups(link)?;
        let mut parts = store.unfinished_parts(link)?;
        // Held, not ended: the account is looked up again at the next step.
        parts.retain(|part| !unchecked.contains(&part.send.id));
        let mut ready = match due(&parts, now) {
            Ok(ready) => ready,
            Err(wait) => return Ok(SendStep::Wait(wait)),
        };
        // An attempt at a part to a group goes on to its end before anything else.
        let under_way = self.group_attempt.and_then(|attempt| {
            let part = ready.iter().find(|part| attempt.is_at(part))?;
            Some((*part).clone())
        });
        if let Some(part) = under_way {
            return self.prepare(link, &part);
        }
        // A part to a group that Signal cannot be asked about now holds back nobody else.
        let moment = self.moment();
        ready.retain(|part| {
            groups
                .iter()
                .find(|group| group.id.chat() == part.send.chat)
                .is_none_or(|group| self.memberships.may_ask_for_send(group.id, moment))
        });
        if ready.is_empty() {
            return Ok(UNTIL_SOMETHING_CHANGES);
        }
        let Some((store, _)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let attempts = counted(&store.send_attempts()?, now);
        if let Some(wait) = wait_for_room(&attempts, now) {
            return Ok(SendStep::Wait(wait));
        }
        let asked_by = store.app_sends(link)?;
        let waiting: Vec<(Option<ScopeId>, ChatId)> = ready
            .iter()
            .map(|part| {
                let asked = asked_by.iter().find(|(send, _)| *send == part.send.id);
                (asked.map(|(_, scope)| scope.clone()), part.send.chat)
            })
            .collect();
        let Some((index, (app, chat))) = self
            .turns
            .next(&waiting)
            .and_then(|index| Some((index, waiting.get(index)?.clone())))
        else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let Some(part) = ready.get(index) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let step = self.prepare(link, part)?;
        // Of a part to a group, asking who is in it takes the turn.
        if matches!(step, SendStep::Submit { .. } | SendStep::CheckGroup(_)) {
            self.turns.took(app, chat);
        }
        Ok(step)
    }

    /// A session that got no answer for a month cannot be written in. It is set aside here, so
    /// that a new one is started before it is needed, for a copy as for a part.
    fn retire_expired_sessions(
        &mut self,
        link: LinkNumber,
        chat: AccountId,
        now: SystemTime,
    ) -> Result<(), NotSaved> {
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        let is_one_of_ours = store.attempt(link, |change| -> Result<bool, RecordsFailure> {
            set_aside_expired(change, from.us.identity, chat, now)?;
            set_aside_expired(change, from.us.identity, from.us.account, now)
        })??;
        if is_one_of_ours {
            self.own_devices_known = None;
        }
        Ok(())
    }

    pub(super) fn queue_resend_request(
        &mut self,
        link: LinkNumber,
        contact: AccountId,
        content: Vec<u8>,
    ) {
        let waiting = self
            .resend_requests
            .iter()
            .filter(|request| request.contact == contact)
            .count();
        // A hold on sending can outlast many allowances, so what waits is bounded too.
        if waiting < REPAIRS_PER_CONTACT_EACH_DAY {
            record(LogEvent::ResendRequested);
            self.resend_requests.push_back(ResendRequest {
                link,
                contact,
                content,
            });
        } else {
            record(LogEvent::RepairUsedUp);
        }
        // For the session the next message to them starts.
        self.look_up_devices_of(contact);
        self.send_changes.send_replace(());
    }

    fn look_up_devices_of(&mut self, account: AccountId) {
        if !self.devices_to_look_up.contains(&account) {
            self.devices_to_look_up.push(account);
        }
    }

    /// What the oldest request needs next, if one may still be made.
    fn next_resend_request(&mut self, link: LinkNumber) -> Result<Option<SendStep>, NotSaved> {
        while let Some(request) = self.resend_requests.pop_front() {
            if request.link != link {
                continue;
            }
            let Some((store, from)) = self.current_link(link) else {
                return Ok(None);
            };
            let known = Chat::read(store, from, request.contact)?;
            let may_be_asked = known.contact.is_some()
                || (is_member(store, from, request.contact)?
                    && !store.is_revoked(from.us.account, request.contact)?);
            if !may_be_asked || known.is_suspended {
                continue;
            }
            if self.devices_to_look_up.contains(&request.contact) {
                let account = request.contact;
                self.resend_requests.push_front(request);
                return Ok(Some(SendStep::LookUp(account)));
            }
            let Some((store, from)) = self.current_link(link) else {
                return Ok(None);
            };
            let made = store.attempt(link, |change| {
                request_to_each_device(change, from.us, &request)
            })??;
            let Some(messages) = made else {
                continue;
            };
            let since_1970 = self.clock.now().duration_since(SystemTime::UNIX_EPOCH);
            let sent_milliseconds = since_1970
                .ok()
                .and_then(|length| u64::try_from(length.as_millis()).ok())
                .ok_or(NotSaved)?;
            return Ok(Some(SendStep::AskAgain(Submission {
                destination: request.contact,
                sent_milliseconds,
                messages,
            })));
        }
        Ok(None)
    }

    fn asked_again(
        &mut self,
        link: LinkNumber,
        contact: AccountId,
        answer: &SubmissionAnswer,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        heed(store, link, answer, now)?;
        store.attempt(link, |change| forget_outdated(change, contact, answer))??;
        Ok(())
    }

    /// Makes a due part ready to submit, or says what is needed first.
    fn prepare(&mut self, link: LinkNumber, part: &SendPart) -> Result<SendStep, NotSaved> {
        if !part.members.is_empty() {
            return self.prepare_group(link, part);
        }
        let chat = part.send.chat.contact();
        let now = self.clock.now();
        self.retire_expired_sessions(link, chat, now)?;
        let knows_our_devices = self.own_devices_known == Some(link);
        let is_to_be_looked_up = self.devices_to_look_up.contains(&chat);
        let Some((store, from)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        // So that there is someone to copy the part to once it is accepted.
        if !knows_our_devices {
            return Ok(SendStep::LookUp(from.us.account));
        }
        if is_to_be_looked_up {
            return Ok(SendStep::LookUp(chat));
        }
        // What has no contact was ended before the part was chosen.
        let Some(contact) = store.contact(link, chat)? else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let version = store
            .chat_timer(link, chat)?
            .map_or(0, |timer| timer.version);
        let made = store.attempt(link, |change| {
            prepare_submission(change, from, &contact, part, version, now)
        })?;
        match made {
            Ok(submission) => {
                self.submitted_timer_version = version;
                Ok(SendStep::Submit {
                    send: part.send.id,
                    number: part.number,
                    submission,
                })
            }
            Err(Unready::NoSession) => Ok(SendStep::LookUp(chat)),
            Err(Unready::Unusable(device)) => self.renew_session(link, part, chat, device),
            Err(Unready::Data) => Err(NotSaved),
        }
    }

    /// Drops a session that cannot be written in, and puts off the part until there is a new one.
    fn renew_session(
        &mut self,
        link: LinkNumber,
        part: &SendPart,
        account: AccountId,
        device: DeviceId,
    ) -> Result<SendStep, NotSaved> {
        let now = self.clock.now();
        let Some((store, from)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let peer = PeerDevice { account, device };
        store.attempt(link, |change| {
            change.remove(RecordKey::Session(from.us.identity, peer))
        })??;
        put_off(store, link, part.send.chat, now)?;
        self.group_attempt = None;
        self.look_up_devices_of(account);
        Ok(SendStep::Wait(wait_after(part.attempts.saturating_add(1))))
    }

    /// Makes the next member's turn at a part to a group ready, once Signal has just said who is
    /// in the group.
    fn prepare_group(&mut self, link: LinkNumber, part: &SendPart) -> Result<SendStep, NotSaved> {
        let moment = self.moment();
        let attempt = self.group_attempt.filter(|attempt| {
            attempt.is_at(part) && moment.passed_since(attempt.checked) <= CONFIRMATION_LIFETIME
        });
        let Some((store, from)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        // What has no approved group was ended before the part was chosen.
        let Some(group) = store.group_in_chat(link, part.send.chat)? else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        let Some(attempt) = attempt else {
            let check = GroupCheck {
                send: part.send.id,
                number: part.number,
                group: group.id,
                ours: from.us.account,
                key: group.key,
            };
            self.memberships.asking_for_send(group.id, moment);
            return Ok(SendStep::CheckGroup(check));
        };
        let recipients: Vec<AccountId> = group
            .audience
            .recipients(&group.membership, from.us.account)
            .collect();
        store.attempt(link, |change| {
            change.skip_members(part.send.id, part.number, |account| {
                recipients.contains(&account)
            })
        })??;
        let next = part.members.iter().find(|member| {
            member.state == PartState::Waiting && recipients.contains(&member.account)
        });
        let Some(member) = next.map(|member| member.account) else {
            // Everyone left who had not had their turn, which ended the part.
            self.group_attempt = None;
            let now = self.clock.now();
            if let Some((store, from)) = self.current_link(link) {
                copy_partly_sent(store, from, part, now)?;
            }
            return Ok(SendStep::Wait(Duration::ZERO));
        };
        self.prepare_turn(link, part, &group, member, attempt)
    }

    fn prepare_turn(
        &mut self,
        link: LinkNumber,
        part: &SendPart,
        group: &Group,
        member: AccountId,
        attempt: GroupAttempt,
    ) -> Result<SendStep, NotSaved> {
        let now = self.clock.now();
        self.retire_expired_sessions(link, member, now)?;
        let knows_our_devices = self.own_devices_known == Some(link);
        let is_to_be_looked_up = self.devices_to_look_up.contains(&member);
        let Some((store, from)) = self.current_link(link) else {
            return Ok(UNTIL_SOMETHING_CHANGES);
        };
        if !knows_our_devices {
            return Ok(SendStep::LookUp(from.us.account));
        }
        let identity = match store.contact(link, member)? {
            Some(contact) => Some(contact.identity),
            None => store.member_identity(from.us.account, member)?,
        };
        let Some(identity) = identity.filter(|_| !is_to_be_looked_up) else {
            return Ok(SendStep::LookUp(member));
        };
        let made = store.attempt(link, |change| {
            prepare_member(change, from, (member, identity), part, group, attempt, now)
        })?;
        match made {
            Ok(submission) => {
                self.group_attempt = Some(GroupAttempt {
                    is_counted: true,
                    ..attempt
                });
                self.submitted_timer_version = 0;
                Ok(SendStep::Submit {
                    send: part.send.id,
                    number: part.number,
                    submission,
                })
            }
            Err(Unready::NoSession) => Ok(SendStep::LookUp(member)),
            Err(Unready::Unusable(device)) => self.renew_session(link, part, member, device),
            Err(Unready::Data) => Err(NotSaved),
        }
    }

    /// Opens the attempt the check was for, or puts the part off.
    fn group_checked(
        &mut self,
        link: LinkNumber,
        check: &GroupCheck,
        answer: &Result<GroupState, GroupFailure>,
    ) -> Result<(), NotSaved> {
        self.checked_for_send(link, check.group, check.ours, check.key, answer);
        let moment = self.moment();
        if self.memberships.of(check.group).holds(moment) {
            // The same attempt goes on when the check was only to renew Signal's word.
            let is_counted = self.group_attempt.is_some_and(|attempt| {
                (attempt.send, attempt.number) == (check.send, check.number) && attempt.is_counted
            });
            self.group_attempt = Some(GroupAttempt {
                send: check.send,
                number: check.number,
                checked: moment,
                is_counted,
            });
            return Ok(());
        }
        self.group_attempt = None;
        let now = self.clock.now();
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        put_off(store, link, check.group.chat(), now)
    }

    fn put_back(&mut self, link: LinkNumber, send: SendId, number: u16) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        store.attempt(link, |change| {
            change.settle(send, number, PartOutcome::TryAgain(now))
        })??;
        Ok(())
    }

    fn answered(
        &mut self,
        link: LinkNumber,
        send: SendId,
        number: u16,
        answer: &SubmissionAnswer,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        // The sends of an earlier link have their results already.
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        let parts = store.unfinished_parts(link)?;
        let Some(part) = parts.iter().find(|part| {
            part.send.id == send && part.number == number && part.state == PartState::Attempting
        }) else {
            // A change gave up on this part, and its outcome stays unknown. What Signal asks, or
            // no longer asks, holds all the same.
            heed(store, link, answer, now)?;
            if *answer == SubmissionAnswer::Accepted {
                end_verification(store, link)?;
            }
            return Ok(());
        };
        if *answer == SubmissionAnswer::Accepted {
            return self.accepted(link, part, now);
        }
        let member = part
            .members
            .iter()
            .find(|member| member.state == PartState::Attempting)
            .map(|member| member.account);
        save_refusal(store, link, part, answer, now)?;
        if answer.lacks_devices() {
            self.look_up_devices_of(member.unwrap_or_else(|| part.send.chat.contact()));
        }
        if member.is_some() {
            match answer.part_state() {
                // Whatever is left of the part is tried anew, with Signal asked again.
                PartState::Waiting => self.group_attempt = None,
                PartState::Refused if is_last_turn(part) => {
                    if let Some((store, from)) = self.current_link(link) {
                        copy_partly_sent(store, from, part, now)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn accepted(
        &mut self,
        link: LinkNumber,
        part: &SendPart,
        now: SystemTime,
    ) -> Result<(), NotSaved> {
        let version = self.submitted_timer_version;
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        let failure = save_accepted(store, from, part, version, now)?;
        end_verification(store, link)?;
        match failure {
            Some(Unready::Unusable(device)) => {
                let peer = PeerDevice {
                    account: from.us.account,
                    device,
                };
                store.attempt(link, |change| {
                    change.remove(RecordKey::Session(from.us.identity, peer))
                })??;
            }
            Some(Unready::NoSession) => {}
            Some(Unready::Data) | None => return Ok(()),
        }
        // Our devices are looked up again before the next part.
        self.own_devices_known = None;
        Ok(())
    }

    /// The copy was tried, and that is the end of it, whatever the answer.
    fn copied(
        &mut self,
        link: LinkNumber,
        send: SendId,
        number: u16,
        answer: &SubmissionAnswer,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        heed(store, link, answer, now)?;
        let is_synced = *answer == SubmissionAnswer::Accepted;
        store.attempt(link, |change| -> Result<(), NotSaved> {
            forget_outdated(change, from.us.account, answer)?;
            change.finish_copy(send, number, is_synced)?;
            Ok(())
        })??;
        if !is_synced {
            record(LogEvent::SyncFailed);
        }
        if answer.lacks_devices() {
            self.own_devices_known = None;
        }
        Ok(())
    }

    fn take_back_copy(
        &mut self,
        link: LinkNumber,
        send: SendId,
        number: u16,
    ) -> Result<(), NotSaved> {
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        store.attempt(link, |change| change.return_copy(send, number))??;
        Ok(())
    }

    fn looked_up(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        looked_up: Result<Vec<DeviceBundle>, DeviceLookupFailure>,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        if account == from.us.account {
            return self.looked_up_ours(link, looked_up);
        }
        let is_to_wait = matches!(looked_up, Err(DeviceLookupFailure::WaitRequested(_)));
        let outcome = match looked_up {
            Ok(bundles) => self.start_sessions(link, account, &bundles),
            Err(DeviceLookupFailure::NoSuchAccount) => {
                store.stop_chat_sends(link, account.into(), FailureReason::AccountNotFound)?;
                self.refuse_member_of_attempt(link, account)
            }
            Err(DeviceLookupFailure::WaitRequested(length)) => hold_for(store, length, now),
            Err(DeviceLookupFailure::Unavailable) => self.put_off_for(link, account),
        };
        // A request is made once: one that cannot get its sessions is given up.
        if !is_to_wait && self.devices_to_look_up.contains(&account) {
            self.resend_requests
                .retain(|request| request.contact != account);
        }
        outcome
    }

    /// The part to a group that the attempt under way is at.
    fn attempted_part(&mut self, link: LinkNumber) -> Result<Option<SendPart>, NotSaved> {
        let Some(attempt) = self.group_attempt else {
            return Ok(None);
        };
        let Some((store, _)) = self.current_link(link) else {
            return Ok(None);
        };
        let parts = store.unfinished_parts(link)?;
        Ok(parts.into_iter().find(|part| attempt.is_at(part)))
    }

    /// A member Signal has no account for gets nothing of the part being attempted.
    fn refuse_member_of_attempt(
        &mut self,
        link: LinkNumber,
        account: AccountId,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some(part) = self.attempted_part(link)? else {
            return Ok(());
        };
        let is_their_turn = |state| {
            part.members
                .iter()
                .any(|member| member.account == account && member.state == state)
        };
        if !is_their_turn(PartState::Waiting) {
            return Ok(());
        }
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        store.attempt(link, |change| {
            let reason = FailureReason::AccountNotFound;
            change.refuse_member(part.send.id, part.number, account, reason)
        })??;
        let is_last = part
            .members
            .iter()
            .all(|member| member.account == account || member.state != PartState::Waiting);
        if is_last {
            copy_partly_sent(store, from, &part, now)?;
        }
        Ok(())
    }

    /// Puts off what waits for the devices of `account`: the part to their chat, or the part to a
    /// group that is being attempted.
    fn put_off_for(&mut self, link: LinkNumber, account: AccountId) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let chat = self
            .attempted_part(link)?
            .filter(|part| part.members.iter().any(|member| member.account == account))
            .map_or_else(|| account.into(), |part| part.send.chat);
        self.group_attempt = None;
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        put_off(store, link, chat, now)
    }

    /// Starts a session with each other device of ours. A part does not wait for this to succeed.
    fn looked_up_ours(
        &mut self,
        link: LinkNumber,
        looked_up: Result<Vec<DeviceBundle>, DeviceLookupFailure>,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        let mut bundles = match looked_up {
            Ok(bundles) => bundles,
            Err(DeviceLookupFailure::WaitRequested(length)) => {
                return hold_for(store, length, now);
            }
            Err(_cause) => {
                return self.looked_up_our_devices(link, from);
            }
        };
        let ours = store
            .attempt(link, |change| {
                change.record(RecordKey::Identity(from.us.identity))
            })??
            .and_then(|record| public_identity(&record))
            .ok_or(NotSaved)?;
        // Every device of an account holds its identity, and we have no session with ourselves.
        bundles.retain(|bundle| bundle.identity == ours && bundle.device != from.us.device);
        let started = store.attempt(link, |change| {
            sessions_with(change, from.us, from.us.account, ours, &bundles, now)
        })?;
        if matches!(started, Err(Unready::Data)) {
            return Err(NotSaved);
        }
        self.looked_up_our_devices(link, from)
    }

    /// Our devices have been asked for, and are not asked for again before the next part. A note
    /// to oneself, which has nowhere else to go, waits while there is no session with any.
    fn looked_up_our_devices(
        &mut self,
        link: LinkNumber,
        from: SendingLink,
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        self.own_devices_known = Some(link);
        self.devices_to_look_up
            .retain(|account| *account != from.us.account);
        let Some((store, _)) = self.current_link(link) else {
            return Ok(());
        };
        let devices = store.attempt(link, |change| {
            change.session_devices(from.us.identity, from.us.account)
        })??;
        if devices.is_empty() {
            put_off(store, link, from.us.account.into(), now)?;
        }
        Ok(())
    }

    fn start_sessions(
        &mut self,
        link: LinkNumber,
        account: AccountId,
        bundles: &[DeviceBundle],
    ) -> Result<(), NotSaved> {
        let now = self.clock.now();
        let Some((store, from)) = self.current_link(link) else {
            return Ok(());
        };
        // Someone removed meanwhile has their sends ended before the next part is chosen.
        let identity = match store.contact(link, account)? {
            Some(contact) => contact.identity,
            None if is_member(store, from, account)? => {
                let kept = store.member_identity(from.us.account, account)?;
                // A member who is no contact is held to the first identity seen of them.
                let Some(identity) = kept.or_else(|| bundles.first().map(|one| one.identity))
                else {
                    return Ok(());
                };
                if kept.is_none() {
                    store.attempt(link, |change| {
                        change.save_member_identity(from.us.account, account, identity)
                    })??;
                }
                identity
            }
            None => return Ok(()),
        };
        if let Some(other) = bundles.iter().find(|bundle| bundle.identity != identity) {
            // Should saving fail, the denial holds and nothing is sent until it is saved.
            self.deny(from.us.account, account, other.identity);
            return Ok(());
        }
        let started = store.attempt(link, |change| {
            sessions_with(change, from.us, account, identity, bundles, now)?;
            let devices = change.session_devices(from.us.identity, account)?;
            if devices.is_empty() {
                return Err(Unready::NoSession);
            }
            Ok(())
        })?;
        match started {
            Ok(()) => {
                self.devices_to_look_up.retain(|other| *other != account);
                Ok(())
            }
            Err(Unready::NoSession | Unready::Unusable(_)) => self.put_off_for(link, account),
            Err(Unready::Data) => Err(NotSaved),
        }
    }
}
