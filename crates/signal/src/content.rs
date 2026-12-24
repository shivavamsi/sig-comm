//! What a decrypted message says. Only a standalone text is for an app: everything else is dropped
//! and counted, or is housekeeping between Signal's apps.

use libsignal_protocol::{Aci, ServiceId};
use prost::Message;
use sig_comm_core::admission::{DiscardReason, Meaning};
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::formatting::StyleRange;
use sig_comm_core::link::AccountId;
use sig_comm_core::send_state::Quoted;
use sig_comm_core::text_message::TextMessage;

use crate::proto::{
    Content, DataMessage, PniSignatureMessage, SyncMessage, content, data_message, sync_message,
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

/// `sent_milliseconds` is the time on the envelope, which a message must repeat.
#[must_use]
pub fn read(plaintext: &[u8], sent_milliseconds: Option<u64>, writer: Writer) -> Meaning {
    let unreadable = discard(DiscardReason::Unreadable, None);
    let Some(decoded) = unpad(plaintext).and_then(|bytes| Content::decode(bytes).ok()) else {
        return unreadable;
    };
    match (decoded.content, writer) {
        (Some(content::Content::DataMessage(message)), _) => {
            if message.timestamp.is_none() || message.timestamp != sent_milliseconds {
                return unreadable;
            }
            match writer {
                Writer::Contact => direct(message),
                Writer::OurDevice => HOUSEKEEPING,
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
        ) => discard(DiscardReason::Unsupported, None),
        _ => HOUSEKEEPING,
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

/// A message a contact wrote to this account.
fn direct(message: DataMessage) -> Meaning {
    let timer = timer_of(&message);
    if message.group_v2.is_some() {
        return discard(DiscardReason::Unsupported, timer);
    }
    if has_flag(&message, END_SESSION | PROFILE_KEY_UPDATE | TIMER_UPDATE) {
        return Meaning::Control { timer };
    }
    let is_content = has_text(&message) || carries_more_than_text(&message);
    if !is_content {
        return Meaning::Control { timer };
    }
    if timer.is_some_and(ChatTimer::is_active) {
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

/// The copy of a message the account's phone sent: only the timer of that chat is learned from it.
fn sent_by_us(content: Option<sync_message::Content>) -> Meaning {
    let Some(sync_message::Content::Sent(sent)) = content else {
        return HOUSEKEEPING;
    };
    let Some(message) = sent.message else {
        return HOUSEKEEPING;
    };
    let to = match sent.destination_service_id_binary.as_deref() {
        Some(bytes) if !bytes.is_empty() => ServiceId::parse_from_service_id_binary(bytes),
        _ => sent
            .destination_service_id
            .as_deref()
            .and_then(ServiceId::parse_from_service_id_string),
    };
    match to {
        Some(id @ ServiceId::Aci(_)) if message.group_v2.is_none() => Meaning::SentByUs {
            to: AccountId::from_bytes(id.raw_uuid().into_bytes()),
            timer: timer_of(&message),
        },
        _ => HOUSEKEEPING,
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
    let content = Content {
        content: Some(content::Content::DataMessage(data_message(
            text,
            styles,
            sent_milliseconds,
            timer_version,
            quoted,
        ))),
        pni_signature_message: link.map(|link| PniSignatureMessage {
            pni: Some(link.phone_number_identity.bytes().to_vec()),
            signature: Some(link.signature.clone()),
        }),
        ..Content::default()
    };
    pad(&content.encode_to_vec())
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
    let id = ServiceId::Aci(Aci::from_uuid_bytes(*to.bytes()));
    let written = id.service_id_string();
    let binary = id.service_id_binary();
    let sent = sync_message::Sent {
        destination_service_id: Some(written.clone()),
        destination_service_id_binary: Some(binary.clone()),
        timestamp: Some(sent_milliseconds),
        message: Some(data_message(
            text,
            styles,
            sent_milliseconds,
            timer_version,
            quoted,
        )),
        unidentified_status: vec![sync_message::sent::UnidentifiedDeliveryStatus {
            destination_service_id: Some(written),
            destination_service_id_binary: Some(binary),
            unidentified: Some(false),
            ..sync_message::sent::UnidentifiedDeliveryStatus::default()
        }],
        ..sync_message::Sent::default()
    };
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
