//! What a decrypted message says. Only a standalone text is for an app: everything else is dropped
//! and counted, or is housekeeping between Signal's apps.

use libsignal_protocol::{Aci, ServiceId};
use prost::Message;
use sig_comm_core::admission::{DiscardReason, Meaning};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::formatting::StyleRange;
use sig_comm_core::group::GroupKey;
use sig_comm_core::link::AccountId;
use sig_comm_core::send_state::Quoted;
use sig_comm_core::text_message::TextMessage;

use crate::proto::{
    Content, DataMessage, GroupContextV2, PniSignatureMessage, SyncMessage, content, data_message,
    sync_message,
};
use crate::styles::body_ranges;

/// The kind of attachment in which Signal's apps put the rest of a long text.
pub(crate) const LONG_TEXT_TYPE: &str = "text/x-signal-plain";
/// The newest message features Signal's apps define.
const KNOWN_PROTOCOL_VERSION: u32 = 8;
/// Signal's apps pad a message up to the next multiple of this, less one.
const PADDING_BLOCK_BYTES: usize = 80;
const PADDING_START: u8 = 0x80;

const END_SESSION: u32 = 1;
const TIMER_UPDATE: u32 = 2;
const PROFILE_KEY_UPDATE: u32 = 4;

/// Who encrypted a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Writer {
    Contact,
    /// Another device of our own account.
    OurDevice,
}

/// The group a message says it was written in. The writer's word, and nothing more: who is in the
/// group is asked of Signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupContext {
    pub key: GroupKey,
    /// The revision of the group the writer knew.
    pub revision: u32,
}

/// Where another device of our account sent what it wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SentCopy {
    /// Whom a direct message was written to. `None` for one written in a group.
    pub to: Option<AccountId>,
    /// When it was written. `None` when the copy and the message disagree, and no app gets it.
    pub milliseconds: Option<u64>,
}

/// What a decrypted message holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    pub meaning: Meaning,
    /// Set for a message of a group, which must never be taken for one of a direct chat.
    pub group: Option<GroupContext>,
    /// What the writer's later messages to groups are read with, to be kept for their device.
    pub sender_key: Option<Vec<u8>>,
    /// Set for the copy of a message that our account wrote on another device.
    pub sent_copy: Option<SentCopy>,
}

/// Adds the padding that hides how long a message is.
#[must_use]
pub fn pad(content: &[u8]) -> Vec<u8> {
    let blocks = content
        .len()
        .saturating_add(2)
        .div_ceil(PADDING_BLOCK_BYTES);
    let length = blocks.saturating_mul(PADDING_BLOCK_BYTES).saturating_sub(1);
    let mut padded = Vec::with_capacity(length);
    padded.extend_from_slice(content);
    padded.push(PADDING_START);
    padded.resize(length, 0);
    padded
}

/// The content without its padding, or `None` when it is not padded as Signal's apps pad it.
#[must_use]
pub fn unpad(padded: &[u8]) -> Option<&[u8]> {
    let end = padded.iter().rposition(|&byte| byte != 0)?;
    let (content, rest) = padded.split_at_checked(end)?;
    (rest.first() == Some(&PADDING_START)).then_some(content)
}

const fn discard(reason: DiscardReason, timer: Option<ChatTimer>) -> Meaning {
    Meaning::Discard { reason, timer }
}

const HOUSEKEEPING: Meaning = Meaning::Control { timer: None };

const fn of_no_group(meaning: Meaning) -> Reading {
    Reading {
        meaning,
        group: None,
        sender_key: None,
        sent_copy: None,
    }
}

/// `sent_milliseconds` is the time on the envelope, which a message must repeat.
#[must_use]
pub fn read(plaintext: &[u8], sent_milliseconds: Option<u64>, writer: Writer) -> Reading {
    let unreadable = of_no_group(discard(DiscardReason::Unreadable, None));
    let Some(decoded) = unpad(plaintext).and_then(|bytes| Content::decode(bytes).ok()) else {
        return unreadable;
    };
    let sender_key = decoded.sender_key_distribution_message;
    let reading = match (decoded.content, writer) {
        (Some(content::Content::DataMessage(message)), _) => {
            if message.timestamp.is_none() || message.timestamp != sent_milliseconds {
                return unreadable;
            }
            match writer {
                Writer::Contact => written_to_us(message),
                Writer::OurDevice => of_no_group(HOUSEKEEPING),
            }
        }
        (Some(content::Content::SyncMessage(sync)), Writer::OurDevice) => sent_by_us(sync.content),
        (
            Some(
                content::Content::SyncMessage(_)
                | content::Content::EditMessage(_)
                | content::Content::CallMessage(_)
                | content::Content::StoryMessage(_),
            ),
            Writer::Contact,
        ) => of_no_group(discard(DiscardReason::Unsupported, None)),
        _ => of_no_group(HOUSEKEEPING),
    };
    Reading {
        sender_key,
        ..reading
    }
}

/// The group a message names, or `Err` when what it names is no group key.
fn group_of(message: &DataMessage) -> Result<Option<GroupContext>, ()> {
    let Some(group) = &message.group_v2 else {
        return Ok(None);
    };
    let key = group
        .master_key
        .as_deref()
        .and_then(|bytes| bytes.try_into().ok());
    Ok(Some(GroupContext {
        key: GroupKey::from_bytes(key.ok_or(())?),
        revision: group.revision.unwrap_or(0),
    }))
}

fn written_to_us(message: DataMessage) -> Reading {
    match group_of(&message) {
        Ok(group) => Reading {
            group,
            ..of_no_group(meaning_of(message))
        },
        Err(()) => of_no_group(discard(DiscardReason::Unreadable, None)),
    }
}

fn has_flag(message: &DataMessage, flag: u32) -> bool {
    message.flags.unwrap_or(0) & flag != 0
}

/// Whether it carries anything that is more than a text or a decoration of one.
fn carries_more_than_text(message: &DataMessage) -> bool {
    !message.attachments.is_empty()
        || !message.contact.is_empty()
        || message.sticker.is_some()
        || message.reaction.is_some()
        || message.delete.is_some()
        || message.admin_delete.is_some()
        || message.payment.is_some()
        || message.group_call_update.is_some()
        || message.gift_badge.is_some()
        || message.poll_create.is_some()
        || message.poll_vote.is_some()
        || message.poll_terminate.is_some()
        || message.pin_message.is_some()
        || message.unpin_message.is_some()
        || message.story_context.is_some()
        || message.is_view_once == Some(true)
        || message
            .required_protocol_version
            .is_some_and(|version| version > KNOWN_PROTOCOL_VERSION)
}

fn has_text(message: &DataMessage) -> bool {
    message.body.as_deref().is_some_and(|body| !body.is_empty())
}

/// What a message tells about the timer of its direct chat, when it tells anything.
fn timer_of(message: &DataMessage) -> Option<ChatTimer> {
    let is_housekeeping = has_flag(message, END_SESSION | PROFILE_KEY_UPDATE);
    if message.group_v2.is_some() || is_housekeeping {
        return None;
    }
    let timer = ChatTimer {
        seconds: message.expire_timer.unwrap_or(0),
        version: message.expire_timer_version.unwrap_or(0),
    };
    let says_something = has_flag(message, TIMER_UPDATE)
        || has_text(message)
        || carries_more_than_text(message)
        || timer.is_active();
    says_something.then_some(timer)
}

/// A message that was written to be read, by someone else or on another device of ours.
fn meaning_of(message: DataMessage) -> Meaning {
    let timer = timer_of(&message);
    if has_flag(&message, END_SESSION | PROFILE_KEY_UPDATE | TIMER_UPDATE) {
        return Meaning::Control { timer };
    }
    let is_content = has_text(&message) || carries_more_than_text(&message);
    if !is_content {
        return Meaning::Control { timer };
    }
    // A group's timer is not learned from its messages, so `timer` says nothing of it.
    if message.expire_timer.is_some_and(|seconds| seconds > 0) {
        return discard(DiscardReason::Disappearing, timer);
    }
    let is_long = message
        .attachments
        .iter()
        .any(|attachment| attachment.content_type.as_deref() == Some(LONG_TEXT_TYPE));
    if is_long {
        return discard(DiscardReason::LongText, timer);
    }
    if carries_more_than_text(&message) {
        return discard(DiscardReason::Unsupported, timer);
    }
    message
        .body
        .and_then(TextMessage::new)
        .map_or(discard(DiscardReason::TextTooLarge, timer), |text| {
            Meaning::Text { text, timer }
        })
}

/// Whom a direct message was sent to, when that is an account.
fn recipient(sent: &sync_message::Sent) -> Option<AccountId> {
    let to = match sent.destination_service_id_binary.as_deref() {
        Some(bytes) if !bytes.is_empty() => ServiceId::parse_from_service_id_binary(bytes),
        _ => sent
            .destination_service_id
            .as_deref()
            .and_then(ServiceId::parse_from_service_id_string),
    };
    match to {
        Some(id @ ServiceId::Aci(_)) => Some(AccountId::from_bytes(id.raw_uuid().into_bytes())),
        _ => None,
    }
}

/// The copy of a message another device of our account sent.
fn sent_by_us(content: Option<sync_message::Content>) -> Reading {
    let nothing = of_no_group(HOUSEKEEPING);
    let Some(sync_message::Content::Sent(mut sent)) = content else {
        return nothing;
    };
    // An update only says whom an earlier message has reached since.
    if sent.is_recipient_update == Some(true) {
        return nothing;
    }
    let Some(message) = sent.message.take() else {
        return nothing;
    };
    let Ok(group) = group_of(&message) else {
        return nothing;
    };
    let to = match group {
        Some(_) => None,
        None => match recipient(&sent) {
            Some(account) => Some(account),
            None => return nothing,
        },
    };
    let milliseconds = message
        .timestamp
        .filter(|&stated| sent.timestamp == Some(stated));
    let meaning = match milliseconds {
        Some(_) => meaning_of(message),
        None => Meaning::Control {
            timer: timer_of(&message),
        },
    };
    Reading {
        group,
        sent_copy: Some(SentCopy { to, milliseconds }),
        ..of_no_group(meaning)
    }
}

/// The signature with which the phone number's identity vouches for the account's, so that someone
/// who found the account by its number sees one conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneLink {
    pub phone_number_identity: AccountId,
    pub signature: Vec<u8>,
}

/// A quote as we write it: who wrote what is quoted and when, and none of its text.
fn quote(quoted: Quoted) -> data_message::Quote {
    let author = ServiceId::Aci(Aci::from_uuid_bytes(*quoted.author.bytes()));
    data_message::Quote {
        id: Some(quoted.sent_milliseconds),
        author_aci: Some(author.service_id_string()),
        author_aci_binary: Some(quoted.author.bytes().to_vec()),
        r#type: Some(data_message::quote::Type::Normal.into()),
        ..data_message::Quote::default()
    }
}

/// A text as it is written in a chat whose timer is off.
fn data_message(
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    timer_version: u32,
    quoted: Option<Quoted>,
) -> DataMessage {
    DataMessage {
        quote: quoted.map(quote),
        body_ranges: body_ranges(styles),
        body: Some(text.to_owned()),
        timestamp: Some(sent_milliseconds),
        expire_timer_version: Some(timer_version),
        ..DataMessage::default()
    }
}

/// What a contact is sent, before it is encrypted.
#[must_use]
pub fn outgoing_text(
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    timer_version: u32,
    quoted: Option<Quoted>,
    link: Option<&PhoneLink>,
) -> Vec<u8> {
    let message = data_message(text, styles, sent_milliseconds, timer_version, quoted);
    written(message, link)
}

/// A message as it is written in `group`, whose timer comes with its members.
fn group_message(
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    quoted: Option<Quoted>,
    group: GroupContext,
) -> DataMessage {
    DataMessage {
        group_v2: Some(GroupContextV2 {
            master_key: Some(group.key.bytes().to_vec()),
            revision: Some(group.revision),
            group_change: None,
        }),
        expire_timer_version: None,
        ..data_message(text, styles, sent_milliseconds, 0, quoted)
    }
}

/// What each member of a group is sent, before it is encrypted for them.
#[must_use]
pub fn group_text(
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    quoted: Option<Quoted>,
    link: Option<&PhoneLink>,
    group: GroupContext,
) -> Vec<u8> {
    let message = group_message(text, styles, sent_milliseconds, quoted, group);
    written(message, link)
}

fn written(message: DataMessage, link: Option<&PhoneLink>) -> Vec<u8> {
    let content = Content {
        content: Some(content::Content::DataMessage(message)),
        pni_signature_message: link.map(|link| PniSignatureMessage {
            pni: Some(link.phone_number_identity.bytes().to_vec()),
            signature: Some(link.signature.clone()),
        }),
        ..Content::default()
    };
    pad(&content.encode_to_vec())
}

/// How one account that a sent message reached is named in its copy.
fn delivered_to(account: AccountId) -> sync_message::sent::UnidentifiedDeliveryStatus {
    let id = ServiceId::Aci(Aci::from_uuid_bytes(*account.bytes()));
    sync_message::sent::UnidentifiedDeliveryStatus {
        destination_service_id: Some(id.service_id_string()),
        destination_service_id_binary: Some(id.service_id_binary()),
        unidentified: Some(false),
        ..sync_message::sent::UnidentifiedDeliveryStatus::default()
    }
}

/// What the account's other devices are sent about a text written to `to`, before it is encrypted.
#[must_use]
pub fn sent_copy(
    to: AccountId,
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    timer_version: u32,
    quoted: Option<Quoted>,
) -> Vec<u8> {
    let reached = delivered_to(to);
    copied(sync_message::Sent {
        destination_service_id: reached.destination_service_id.clone(),
        destination_service_id_binary: reached.destination_service_id_binary.clone(),
        timestamp: Some(sent_milliseconds),
        message: Some(data_message(
            text,
            styles,
            sent_milliseconds,
            timer_version,
            quoted,
        )),
        unidentified_status: vec![reached],
        ..sync_message::Sent::default()
    })
}

/// What the account's other devices are sent about a text written to a group, naming the members
/// it reached.
#[must_use]
pub fn group_copy(
    reached: &[AccountId],
    text: &str,
    styles: &[StyleRange],
    sent_milliseconds: u64,
    quoted: Option<Quoted>,
    group: GroupContext,
) -> Vec<u8> {
    copied(sync_message::Sent {
        timestamp: Some(sent_milliseconds),
        message: Some(group_message(
            text,
            styles,
            sent_milliseconds,
            quoted,
            group,
        )),
        unidentified_status: reached.iter().copied().map(delivered_to).collect(),
        ..sync_message::Sent::default()
    })
}

fn copied(sent: sync_message::Sent) -> Vec<u8> {
    let content = Content {
        content: Some(content::Content::SyncMessage(SyncMessage {
            content: Some(sync_message::Content::Sent(sent)),
            ..SyncMessage::default()
        })),
        ..Content::default()
    };
    pad(&content.encode_to_vec())
}

#[must_use]
pub fn encode_text(text: &str, timestamp: u64) -> Vec<u8> {
    let message = DataMessage {
        body: Some(text.to_owned()),
        timestamp: Some(timestamp),
        ..DataMessage::default()
    };
    let content = Content {
        content: Some(content::Content::DataMessage(message)),
        ..Content::default()
    };
    content.encode_to_vec()
}

/// The text of a message, or `None` for any other or unreadable content.
#[must_use]
pub fn decode_text(bytes: &[u8]) -> Option<String> {
    match Content::decode(bytes).ok()?.content? {
        content::Content::DataMessage(message) => message.body,
        _ => None,
    }
}
