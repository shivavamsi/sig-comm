//! Linking by QR code: the address Signal gives a new connection, and the phone's encrypted answer.

use std::fmt;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_net::chat::ChatConnection;
use libsignal_net::chat::server_requests::ProvisioningEvent;
use libsignal_net::chat::ws::{EventListener, ListenerEvent};
use libsignal_protocol::{IdentityKey, IdentityKeyPair, PrivateKey};
use libsignal_provisioning::RecvProvisionCiphertextState;
use prost::Message as _;
use rand::TryRngCore as _;
use sig_comm_core::limits::{LINK_ANSWER_TIME_LIMIT, MAXIMUM_PROVISIONING_BYTES};
use sig_comm_core::link::AccountId;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::signal_service::{LinkCode, LinkFailure, ScannedAccount};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::connection::{CLOSE_TIME_LIMIT, http_ok};
use crate::proto::ProvisionMessage;
use crate::transport::ReadBudget;

/// An address and an answer are expected. Anything more than a few is dropped.
const INCOMING_MESSAGES: usize = 4;
const LONGEST_ADDRESS: usize = 256;
const LONGEST_CODE: usize = 256;

pub(crate) enum Incoming {
    Address(String),
    Answer(Vec<u8>),
    Oversized,
    Closed,
}

/// The library calls this off the async threads.
pub(crate) fn listener(budget: Arc<ReadBudget>) -> (EventListener, mpsc::Receiver<Incoming>) {
    let (sender, incoming) = mpsc::channel(INCOMING_MESSAGES);
    let listener = Box::new(move |event: ListenerEvent| {
        budget.delivered();
        let received = match ProvisioningEvent::try_from(event) {
            Ok(ProvisioningEvent::ReceivedAddress { address, send_ack }) => {
                // Should the answer not get out, the connection is ending and says so next.
                let _unanswered = send_ack(http_ok());
                Incoming::Address(address)
            }
            Ok(ProvisioningEvent::ReceivedEnvelope { envelope, send_ack }) => {
                let _unanswered = send_ack(http_ok());
                if envelope.len() > MAXIMUM_PROVISIONING_BYTES {
                    Incoming::Oversized
                } else {
                    Incoming::Answer(envelope.to_vec())
                }
            }
            Ok(ProvisioningEvent::Stopped(_)) => Incoming::Closed,
            Ok(ProvisioningEvent::ServerTimestamp(_)) | Err(_) => return,
        };
        // A full channel is a server that sends more than linking has use for.
        let _dropped = sender.try_send(received);
    });
    (listener, incoming)
}

/// Waits for the address of a new connection and offers it as a QR code.
pub(crate) async fn offer(
    chat: ChatConnection,
    mut incoming: mpsc::Receiver<Incoming>,
) -> Result<PendingLink, LinkFailure> {
    let address = match timeout(LINK_ANSWER_TIME_LIMIT, incoming.recv()).await {
        Ok(Some(Incoming::Address(address))) => address,
        Ok(Some(Incoming::Answer(_) | Incoming::Oversized)) => return Err(LinkFailure::BadAnswer),
        Ok(Some(Incoming::Closed) | None) | Err(_) => return Err(LinkFailure::Unreachable),
    };
    let is_address = !address.is_empty()
        && address.len() <= LONGEST_ADDRESS
        && address.bytes().all(|byte| byte.is_ascii_graphic());
    if !is_address {
        return Err(LinkFailure::BadAnswer);
    }
    let mut random = rand::rngs::OsRng.unwrap_err();
    let cipher = RecvProvisionCiphertextState::generate(&mut random);
    let url = link_url(&address, &cipher.public_key());
    Ok(PendingLink {
        chat,
        incoming,
        cipher,
        url,
    })
}

/// The form the phone's camera understands.
fn link_url(address: &str, public_key: &[u8]) -> String {
    let public_key = STANDARD.encode(public_key);
    format!(
        "sgnl://linkdevice?uuid={}&pub_key={}",
        query_encoded(address),
        query_encoded(&public_key)
    )
}

fn query_encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"*-._".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// A connection waiting for the phone that scans its code.
pub struct PendingLink {
    chat: ChatConnection,
    incoming: mpsc::Receiver<Incoming>,
    cipher: RecvProvisionCiphertextState,
    url: String,
}

/// The code would let anyone who reads it answer in the phone's place.
impl fmt::Debug for PendingLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PendingLink")
            .finish_non_exhaustive()
    }
}

impl LinkCode for PendingLink {
    type Scan = PhoneAnswer;

    fn url(&self) -> &str {
        &self.url
    }

    async fn scanned(&mut self) -> Result<PhoneAnswer, LinkFailure> {
        loop {
            match self.incoming.recv().await {
                Some(Incoming::Answer(envelope)) => {
                    return PhoneAnswer::read(&self.cipher, &envelope)
                        .ok_or(LinkFailure::BadAnswer);
                }
                Some(Incoming::Address(_)) => {}
                Some(Incoming::Oversized) => return Err(LinkFailure::BadAnswer),
                Some(Incoming::Closed) | None => return Err(LinkFailure::Unreachable),
            }
        }
    }

    async fn close(self) {
        let _unanswered = timeout(CLOSE_TIME_LIMIT, self.chat.disconnect()).await;
    }
}

/// What linking needs from the phone's answer. The rest of it, among it the account's backup and
/// master keys, is dropped here.
pub struct PhoneAnswer {
    pub(crate) account: AccountId,
    pub(crate) phone_identity: AccountId,
    number: PhoneNumber,
    pub(crate) code: String,
    pub(crate) account_keys: IdentityKeyPair,
    pub(crate) phone_keys: IdentityKeyPair,
}

impl fmt::Debug for PhoneAnswer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PhoneAnswer")
            .finish_non_exhaustive()
    }
}

impl ScannedAccount for PhoneAnswer {
    fn account(&self) -> AccountId {
        self.account
    }

    fn phone_number(&self) -> &PhoneNumber {
        &self.number
    }
}

impl PhoneAnswer {
    fn read(cipher: &RecvProvisionCiphertextState, envelope: &[u8]) -> Option<Self> {
        let plaintext = cipher.decrypt_envelope(envelope).ok()?;
        let message = ProvisionMessage::decode(plaintext.as_slice()).ok()?;
        let code = message
            .provisioning_code
            .filter(|code| !code.is_empty() && code.len() <= LONGEST_CODE)?;
        Some(Self {
            account: identifier(message.aci_binary.as_deref(), message.aci.as_deref())?,
            phone_identity: identifier(message.pni_binary.as_deref(), message.pni.as_deref())?,
            number: PhoneNumber::parse(&message.number?)?,
            code,
            account_keys: identity(
                &message.aci_identity_key_private?,
                message.aci_identity_key_public.as_deref(),
            )?,
            phone_keys: identity(
                &message.pni_identity_key_private?,
                message.pni_identity_key_public.as_deref(),
            )?,
        })
    }
}

/// An identifier sent as bytes, as text or both, in which case they have to agree.
fn identifier(binary: Option<&[u8]>, text: Option<&str>) -> Option<AccountId> {
    let binary = match binary.filter(|bytes| !bytes.is_empty()) {
        Some(bytes) => Some(AccountId::from_bytes(bytes.try_into().ok()?)),
        None => None,
    };
    let text = match text.filter(|text| !text.is_empty()) {
        Some(text) => Some(AccountId::parse(text)?),
        None => None,
    };
    match (binary, text) {
        (Some(one), Some(other)) => (one == other).then_some(one),
        (one, other) => one.or(other),
    }
}

/// The public half follows from the private one. A different one sent along is refused.
fn identity(private_key: &[u8], sent_public_key: Option<&[u8]>) -> Option<IdentityKeyPair> {
    let private_key = PrivateKey::deserialize(private_key).ok()?;
    let public_key = private_key.public_key().ok()?;
    if sent_public_key.is_some_and(|sent| sent != public_key.serialize().as_ref()) {
        return None;
    }
    Some(IdentityKeyPair::new(
        IdentityKey::new(public_key),
        private_key,
    ))
}
