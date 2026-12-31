//! Messages as Signal's apps write them, for tests.

use libsignal_protocol::{Pni, ServiceId};
use prost::Message;
use sig_comm_core::group::GroupKey;
use sig_comm_core::link::AccountId;

use crate::content::{LONG_TEXT_TYPE, pad};
use crate::proto::{
    AttachmentPointer, BodyRange, CallMessage, Content, DataMessage, EditMessage, GroupContextV2,
    NullMessage, PniSignatureMessage, Preview, ReceiptMessage, StoryMessage, SyncMessage,
    TypingMessage, content, data_message, sync_message,
};

/// Something a message can carry besides its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carried {
    File,
    RestOfTheText,
    Reaction,
    Deletion,
    AdminDeletion,
    Sticker,
    Payment,
    SharedContact,
    GroupCall,
    GiftBadge,
    NewPoll,
    PollVote,
    PollEnd,
    Pin,
    Unpin,
    StoryReply,
    ViewOnce,
    Quote,
    LinkPreview,
    Mention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flag {
    EndSession = 1,
    TimerUpdate = 2,
    ProfileKeyUpdate = 4,
    Forwarded = 8,
}

#[derive(Debug, Clone, Default)]
pub struct Written {
    body: Option<String>,
    carried: Option<Carried>,
    expire_seconds: u32,
    timer_version: Option<u32>,
    flag: Option<Flag>,
    group: Option<(GroupKey, u32)>,
    required_version: Option<u32>,
}

impl Written {
    #[must_use]
    pub fn text(body: &str) -> Self {
        Self {
            body: Some(body.to_owned()),
            timer_version: Some(1),
            ..Self::default()
        }
    }

    /// A message without a text.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            timer_version: Some(1),
            ..Self::default()
        }
    }

    #[must_use]
    pub const fn with(mut self, carried: Carried) -> Self {
        self.carried = Some(carried);
        self
    }

    #[must_use]
    pub const fn timer(mut self, seconds: u32, version: u32) -> Self {
        self.expire_seconds = seconds;
        self.timer_version = Some(version);
        self
    }

    #[must_use]
    pub const fn flagged(mut self, flag: Flag) -> Self {
        self.flag = Some(flag);
        self
    }

    /// Written in the group with this key, as its writer knew it at `revision`.
    #[must_use]
    pub const fn in_group(mut self, key: GroupKey, revision: u32) -> Self {
        self.group = Some((key, revision));
        self
    }

    #[must_use]
    pub const fn requiring(mut self, version: u32) -> Self {
        self.required_version = Some(version);
        self
    }

    fn data_message(&self, sent_milliseconds: u64) -> DataMessage {
        let mut message = DataMessage {
            body: self.body.clone(),
            timestamp: Some(sent_milliseconds),
            expire_timer: Some(self.expire_seconds).filter(|&seconds| seconds > 0),
            expire_timer_version: self.timer_version,
            flags: self.flag.map(|flag| flag as u32),
            group_v2: self.group.map(|(key, revision)| GroupContextV2 {
                master_key: Some(key.bytes().to_vec()),
                revision: Some(revision),
                group_change: None,
            }),
            required_protocol_version: self.required_version,
            ..DataMessage::default()
        };
        if let Some(carried) = self.carried {
            carry(&mut message, carried);
        }
        message
    }

    /// Encoded and padded, as an app encrypts it.
    #[must_use]
    pub fn encoded(&self, sent_milliseconds: u64) -> Vec<u8> {
        padded(content::Content::DataMessage(
            self.data_message(sent_milliseconds),
        ))
    }
}

fn carry(message: &mut DataMessage, carried: Carried) {
    let file = |kind: &str| AttachmentPointer {
        content_type: Some(kind.to_owned()),
        ..AttachmentPointer::default()
    };
    match carried {
        Carried::File => message.attachments.push(file("image/jpeg")),
        Carried::RestOfTheText => message.attachments.push(file(LONG_TEXT_TYPE)),
        Carried::Reaction => message.reaction = Some(data_message::Reaction::default()),
        Carried::Deletion => message.delete = Some(data_message::Delete::default()),
        Carried::AdminDeletion => message.admin_delete = Some(data_message::AdminDelete::default()),
        Carried::Sticker => message.sticker = Some(data_message::Sticker::default()),
        Carried::Payment => message.payment = Some(data_message::Payment::default()),
        Carried::SharedContact => message.contact.push(data_message::Contact::default()),
        Carried::GroupCall => {
            message.group_call_update = Some(data_message::GroupCallUpdate::default());
        }
        Carried::GiftBadge => message.gift_badge = Some(data_message::GiftBadge::default()),
        Carried::NewPoll => message.poll_create = Some(data_message::PollCreate::default()),
        Carried::PollVote => message.poll_vote = Some(data_message::PollVote::default()),
        Carried::PollEnd => message.poll_terminate = Some(data_message::PollTerminate::default()),
        Carried::Pin => message.pin_message = Some(data_message::PinMessage::default()),
        Carried::Unpin => message.unpin_message = Some(data_message::UnpinMessage::default()),
        Carried::StoryReply => message.story_context = Some(data_message::StoryContext::default()),
        Carried::ViewOnce => message.is_view_once = Some(true),
        Carried::Quote => message.quote = Some(data_message::Quote::default()),
        Carried::LinkPreview => message.preview.push(Preview::default()),
        Carried::Mention => message.body_ranges.push(BodyRange::default()),
    }
}

fn wrapped(content: &Content) -> Vec<u8> {
    pad(&content.encode_to_vec())
}

fn padded(content: content::Content) -> Vec<u8> {
    wrapped(&Content {
        content: Some(content),
        ..Content::default()
    })
}

/// Content that is not a message to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Other {
    Receipt,
    Typing,
    Call,
    Story,
    Edit,
    Padding,
    RetryRequest,
    SenderKey,
    PhoneNumberSignature,
    Nothing,
    /// Something one of the account's devices tells the others, other than what it sent.
    SyncedContacts,
    /// A text of a group that is not named by a key, sent at time zero.
    GroupWithoutKey,
}

#[must_use]
pub fn other(kind: Other) -> Vec<u8> {
    match kind {
        Other::Receipt => padded(content::Content::ReceiptMessage(ReceiptMessage::default())),
        Other::Typing => padded(content::Content::TypingMessage(TypingMessage::default())),
        Other::Call => padded(content::Content::CallMessage(CallMessage::default())),
        Other::Story => padded(content::Content::StoryMessage(StoryMessage::default())),
        Other::Edit => padded(content::Content::EditMessage(EditMessage::default())),
        Other::Padding => padded(content::Content::NullMessage(NullMessage::default())),
        Other::RetryRequest => padded(content::Content::DecryptionErrorMessage(vec![0; 4])),
        Other::SenderKey => wrapped(&Content {
            sender_key_distribution_message: Some(vec![0; 4]),
            ..Content::default()
        }),
        Other::PhoneNumberSignature => wrapped(&Content {
            pni_signature_message: Some(PniSignatureMessage::default()),
            ..Content::default()
        }),
        Other::Nothing => wrapped(&Content::default()),
        Other::GroupWithoutKey => padded(content::Content::DataMessage(DataMessage {
            body: Some("to a group".to_owned()),
            timestamp: Some(0),
            group_v2: Some(GroupContextV2::default()),
            ..DataMessage::default()
        })),
        Other::SyncedContacts => padded(content::Content::SyncMessage(SyncMessage {
            content: Some(sync_message::Content::Contacts(
                sync_message::Contacts::default(),
            )),
            ..SyncMessage::default()
        })),
    }
}

/// What a device sends before it first writes to a group: the key of those messages.
#[must_use]
pub fn sender_key(key: &[u8]) -> Vec<u8> {
    wrapped(&Content {
        sender_key_distribution_message: Some(key.to_vec()),
        ..Content::default()
    })
}

/// The copy the account's phone sends its other devices of what it wrote to `to`.
#[must_use]
pub fn sent_by_phone(to: AccountId, written: &Written, sent_milliseconds: u64) -> Vec<u8> {
    let sent = sync_message::Sent {
        destination_service_id_binary: Some(to.bytes().to_vec()),
        timestamp: Some(sent_milliseconds),
        message: Some(written.data_message(sent_milliseconds)),
        ..sync_message::Sent::default()
    };
    copy_of(sent)
}

fn copy_of(sent: sync_message::Sent) -> Vec<u8> {
    padded(content::Content::SyncMessage(SyncMessage {
        content: Some(sync_message::Content::Sent(sent)),
        ..SyncMessage::default()
    }))
}

/// How a copy of a sent message can differ from the plain one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Odd {
    /// Only says whom an earlier message has reached since.
    RecipientUpdate,
    /// The copy states another time than the message it holds.
    AnotherTime,
    /// Addressed to a phone number's identity, which is no chat.
    ToPhoneNumber,
    /// Names no one, as the copy of a group message does.
    Unaddressed,
}

/// As [`sent_by_phone`], with one thing about it that is not as usual.
#[must_use]
pub fn odd_copy_by_phone(
    odd: Odd,
    to: AccountId,
    written: &Written,
    sent_milliseconds: u64,
) -> Vec<u8> {
    let other_identity = ServiceId::Pni(Pni::from_uuid_bytes(*to.bytes()));
    let destination = match odd {
        Odd::ToPhoneNumber => Some(other_identity.service_id_binary()),
        Odd::Unaddressed => None,
        Odd::RecipientUpdate | Odd::AnotherTime => Some(to.bytes().to_vec()),
    };
    let stated = sent_milliseconds.saturating_add(u64::from(odd == Odd::AnotherTime));
    copy_of(sync_message::Sent {
        destination_service_id_binary: destination,
        timestamp: Some(stated),
        message: Some(written.data_message(sent_milliseconds)),
        is_recipient_update: (odd == Odd::RecipientUpdate).then_some(true),
        ..sync_message::Sent::default()
    })
}
