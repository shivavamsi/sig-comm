//! An envelope as Signal delivered it, read as far as can be done without a session. A sealed one
//! is opened only as far as the certificate Signal's server signed for its sender.

use std::fmt;

use libsignal_protocol::{
    CiphertextMessageType, IdentityKeyPair, InMemIdentityKeyStore, PreKeySignalMessage, PublicKey,
    ServiceId, Timestamp, sealed_sender_decrypt_to_usmc,
};
use prost::Message;
use sig_comm_core::account::DeviceId;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::MAXIMUM_ENVELOPE_BYTES;
use sig_comm_core::link::AccountId;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::trust::IDENTITY_BYTES;

use crate::proto::{Envelope, envelope};
use crate::sender::{Sender, at_once, identity_of};
use crate::sessions::MessageKind;

/// Not an envelope Signal's server would send: nothing in it can be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed;

/// Without our own key nothing can be said about a sealed sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OurKeyUnreadable;

#[derive(Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The ID Signal's server gave this delivery, the same when it delivers it again.
    pub server_id: ServerId,
    /// When the sender says it was sent.
    pub sent_milliseconds: Option<u64>,
    /// When Signal's server says it took the message.
    pub server_milliseconds: Option<u64>,
    pub addressed_to: Address,
    pub origin: Origin,
}

/// Which of our identities the message was written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Address {
    Unstated,
    Account(AccountId),
    PhoneNumber(AccountId),
}

/// Where an envelope comes from.
#[derive(Debug, PartialEq, Eq)]
pub enum Origin {
    Message(FromDevice),
    /// Signal's note that something was delivered. It carries nothing from anyone.
    Receipt,
    /// Without a sender that can be accepted: unreadable, forged or expired.
    Unidentified,
}

#[derive(PartialEq, Eq)]
pub struct FromDevice {
    pub sender: Sender,
    pub device: DeviceId,
    pub form: Form,
    /// Still encrypted, except for a request to send again.
    pub content: Vec<u8>,
    /// Only from the certificate Signal's server signed, and only when the sender shares it.
    pub phone_number: Option<PhoneNumber>,
}

/// The content is never shown, not even encrypted.
impl fmt::Debug for FromDevice {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FromDevice")
            .field("sender", &self.sender)
            .field("form", &self.form)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// Encrypted in a session between two devices.
    Session(MessageKind),
    /// A request to send again, which is not encrypted.
    Plaintext,
    /// Encrypted for a group.
    Group,
}

/// `our_key_pair` is the saved record of this account's identity.
///
/// # Errors
/// The outer error says our own record cannot be read, the inner one that the envelope cannot.
pub fn open(
    bytes: &[u8],
    our_key_pair: &[u8],
    trust_roots: &[[u8; IDENTITY_BYTES]],
) -> Result<Result<Delivery, Malformed>, OurKeyUnreadable> {
    let ours = IdentityKeyPair::try_from(our_key_pair).map_err(|_cause| OurKeyUnreadable)?;
    Ok(delivery(bytes, ours, trust_roots).ok_or(Malformed))
}

fn delivery(
    bytes: &[u8],
    ours: IdentityKeyPair,
    trust_roots: &[[u8; IDENTITY_BYTES]],
) -> Option<Delivery> {
    if bytes.len() > MAXIMUM_ENVELOPE_BYTES {
        return None;
    }
    let envelope = Envelope::decode(bytes).ok()?;
    let kind = envelope::Type::try_from(envelope.r#type?).ok()?;
    let origin = match kind {
        envelope::Type::Unknown => return None,
        envelope::Type::ServerDeliveryReceipt => Origin::Receipt,
        envelope::Type::UnidentifiedSender => {
            sealed(&envelope, ours, trust_roots).map_or(Origin::Unidentified, Origin::Message)
        }
        envelope::Type::DoubleRatchet => unsealed(&envelope, Form::Session(MessageKind::InSession)),
        envelope::Type::PrekeyMessage => {
            unsealed(&envelope, Form::Session(MessageKind::FirstInSession))
        }
        envelope::Type::PlaintextContent => unsealed(&envelope, Form::Plaintext),
    };
    Some(Delivery {
        server_id: server_id(&envelope)?,
        sent_milliseconds: envelope.client_timestamp,
        server_milliseconds: envelope.server_timestamp,
        addressed_to: addressed_to(&envelope)?,
        origin,
    })
}

/// The binary form of a field, when the server used it. As in Signal's apps it wins over the
/// written one.
fn present(binary: Option<&Vec<u8>>) -> Option<&[u8]> {
    binary.map(Vec::as_slice).filter(|bytes| !bytes.is_empty())
}

fn server_id(envelope: &Envelope) -> Option<ServerId> {
    match present(envelope.server_guid_binary.as_ref()) {
        Some(bytes) => bytes.try_into().ok().map(ServerId::from_bytes),
        None => ServerId::parse(envelope.server_guid.as_deref()?),
    }
}

fn account_of(id: &ServiceId) -> AccountId {
    AccountId::from_bytes(id.raw_uuid().into_bytes())
}

fn addressed_to(envelope: &Envelope) -> Option<Address> {
    let id = match present(envelope.destination_service_id_binary.as_ref()) {
        Some(bytes) => ServiceId::parse_from_service_id_binary(bytes)?,
        None => match envelope.destination_service_id.as_deref() {
            Some(text) => ServiceId::parse_from_service_id_string(text)?,
            None => return Some(Address::Unstated),
        },
    };
    Some(match id {
        ServiceId::Aci(_) => Address::Account(account_of(&id)),
        ServiceId::Pni(_) => Address::PhoneNumber(account_of(&id)),
    })
}

/// The sender Signal's server vouches for on an unsealed envelope.
fn source(envelope: &Envelope) -> Option<AccountId> {
    let id = match present(envelope.source_service_id_binary.as_ref()) {
        Some(bytes) => ServiceId::parse_from_service_id_binary(bytes),
        None => ServiceId::parse_from_service_id_string(envelope.source_service_id.as_deref()?),
    }?;
    // A phone-number identity is not an account that can be trusted.
    matches!(id, ServiceId::Aci(_)).then(|| account_of(&id))
}

fn unsealed(envelope: &Envelope, form: Form) -> Origin {
    let from = || {
        let content = envelope.content.clone().unwrap_or_default();
        let identity = match form {
            Form::Session(MessageKind::FirstInSession) => {
                let message = PreKeySignalMessage::try_from(content.as_slice()).ok()?;
                Some(identity_of(message.identity_key().public_key())?)
            }
            _ => None,
        };
        let device = u8::try_from(envelope.source_device_id?).ok()?;
        Some(FromDevice {
            sender: Sender {
                account: source(envelope)?,
                identity,
            },
            device: DeviceId::new(device)?,
            form,
            content,
            phone_number: None,
        })
    };
    from().map_or(Origin::Unidentified, Origin::Message)
}

fn sealed(
    envelope: &Envelope,
    ours: IdentityKeyPair,
    trust_roots: &[[u8; IDENTITY_BYTES]],
) -> Option<FromDevice> {
    let content = envelope.content.as_deref().unwrap_or_default();
    let keys = InMemIdentityKeyStore::new(ours, 0);
    let message = at_once(sealed_sender_decrypt_to_usmc(content, &keys))?.ok()?;
    let certificate = message.sender().ok()?;
    let roots: Vec<PublicKey> = trust_roots
        .iter()
        .map(|root| PublicKey::deserialize(root))
        .collect::<Result<_, _>>()
        .ok()?;
    let sent_at = Timestamp::from_epoch_millis(envelope.server_timestamp?);
    if !certificate
        .validate_with_trust_roots(&roots, sent_at)
        .ok()?
    {
        return None;
    }
    let form = match message.msg_type().ok()? {
        CiphertextMessageType::Whisper => Form::Session(MessageKind::InSession),
        CiphertextMessageType::PreKey => Form::Session(MessageKind::FirstInSession),
        CiphertextMessageType::Plaintext => Form::Plaintext,
        CiphertextMessageType::SenderKey => Form::Group,
    };
    let device = u8::from(certificate.sender_device_id().ok()?);
    Some(FromDevice {
        sender: Sender {
            account: AccountId::parse(certificate.sender_uuid().ok()?)?,
            identity: Some(identity_of(&certificate.key().ok()?)?),
        },
        device: DeviceId::new(device)?,
        form,
        content: message.contents().ok()?.to_vec(),
        phone_number: certificate.sender_e164().ok()?.and_then(PhoneNumber::parse),
    })
}
