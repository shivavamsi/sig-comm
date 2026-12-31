//! Someone on the simulated Signal who can write to the daemon's account, in each way the real
//! server delivers it and in the ways it must be refused.

use std::sync::Arc;
use std::time::Duration;

use libsignal_protocol::{
    CiphertextMessage, CiphertextMessageType, ContentHint, DeviceId, IdentityKey, IdentityKeyPair,
    IdentityKeyStore, InMemIdentityKeyStore, KeyPair, KyberPayload, KyberPreKeyId, PreKeyBundle,
    PreKeyId, PreKeySignalMessage, PrivateKey, ProtocolAddress, PublicKey, SenderCertificate,
    ServerCertificate, SignalMessage, SignedPreKeyId, Timestamp, UnidentifiedSenderMessageContent,
    create_sender_key_distribution_message, group_encrypt, kem, message_encrypt,
    process_prekey_bundle, sealed_sender_encrypt_from_usmc,
};
use prost::Message;
use rand::{CryptoRng, Rng, TryRngCore as _};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::trust::{IDENTITY_BYTES, Identity};
use uuid::Uuid;

use super::messages::{Written, sender_key};
use super::{Received, Shared, SimulatedSignal};
use crate::envelope::Form;
use crate::proto::{Envelope, envelope};
use crate::sender::{at_once, identity_of};
use crate::sessions::{MessageKind, RetryRequest, retry_request};

const MESSAGE_VERSION: u8 = 4;
/// Names the key a contact writes to groups with. One serves every group here.
const DISTRIBUTION: Uuid = Uuid::from_bytes([0xd1; 16]);
/// The device of the daemon's account that the simulation links.
const OUR_DEVICE: u8 = 2;
const OUR_REGISTRATION_ID: u32 = 1;
const THEIR_REGISTRATION_ID: u32 = 88;
const CERTIFICATE_LIFETIME: Duration = Duration::from_hours(24);
/// The daemon's account keeps one identity across the simulation, so that any contact can write.
const OUR_PRIVATE_KEY: [u8; 32] = [7; 32];

fn random() -> impl Rng + CryptoRng {
    rand::rngs::OsRng.unwrap_err()
}

fn our_keys() -> IdentityKeyPair {
    let private = PrivateKey::deserialize(&OUR_PRIVATE_KEY).expect("a private key");
    let public = private.public_key().expect("a public key");
    IdentityKeyPair::new(IdentityKey::new(public), private)
}

/// The saved record of the daemon's account identity.
#[must_use]
pub fn our_identity_keys() -> Vec<u8> {
    our_keys().serialize().into_vec()
}

/// # Panics
/// Never, as the built-in key is well formed.
#[must_use]
pub fn our_identity() -> Identity {
    identity_of(our_keys().identity_key().public_key()).expect("an identity")
}

/// The keys under which this server signs certificates.
pub(super) struct TrustChain {
    root: KeyPair,
    server: KeyPair,
    certificate: ServerCertificate,
}

impl std::fmt::Debug for TrustChain {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TrustChain").finish_non_exhaustive()
    }
}

impl TrustChain {
    pub(super) fn new() -> Self {
        let mut rng = random();
        let root = KeyPair::generate(&mut rng);
        let server = KeyPair::generate(&mut rng);
        let certificate = ServerCertificate::new(1, server.public_key, &root.private_key, &mut rng)
            .expect("a certificate");
        Self {
            root,
            server,
            certificate,
        }
    }

    pub(super) fn roots(&self) -> Vec<[u8; IDENTITY_BYTES]> {
        let root = self.root.public_key.serialize();
        vec![root.as_ref().try_into().expect("a public key")]
    }
}

pub struct SimulatedContact {
    shared: Arc<Shared>,
    account: AccountId,
    keys: IdentityKeyPair,
    conversation: Option<Conversation>,
}

/// A session this contact's first device holds with the daemon's account, run by Signal's library.
struct Conversation {
    /// The daemon's address this contact writes to.
    to: ProtocolAddress,
    identity: OurIdentity,
}

impl std::fmt::Debug for SimulatedContact {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SimulatedContact")
            .finish_non_exhaustive()
    }
}

impl SimulatedSignal {
    /// Creates `account` with an identity, which Signal gives when asked.
    #[must_use]
    pub fn contact(&self, account: AccountId) -> SimulatedContact {
        let mut contact = SimulatedContact {
            shared: Arc::clone(&self.shared),
            account,
            keys: IdentityKeyPair::generate(&mut random()),
            conversation: None,
        };
        contact.publish();
        contact.open_account();
        contact
    }

    /// The account's own phone, which shares its identity with the daemon.
    #[must_use]
    pub fn own_phone(&self, account: AccountId) -> SimulatedContact {
        let phone = SimulatedContact {
            shared: Arc::clone(&self.shared),
            account,
            keys: our_keys(),
            conversation: None,
        };
        phone.open_account();
        phone
    }
}

/// When a sealed sender's certificate runs out, seen from the time of sending.
enum Certificate<'number> {
    Current,
    /// A current one that also names the phone number of the sender.
    Numbered(&'number str),
    Expired,
    FromAnotherServer,
}

impl SimulatedContact {
    #[must_use]
    pub const fn account(&self) -> AccountId {
        self.account
    }

    /// # Panics
    /// Never, as a generated key is well formed.
    #[must_use]
    pub fn identity(&self) -> Identity {
        identity_of(self.keys.identity_key().public_key()).expect("an identity")
    }

    /// The contact reinstalls: a new identity, which Signal gives from now on.
    pub fn change_identity(&mut self) {
        self.keys = IdentityKeyPair::generate(&mut random());
        self.conversation = None;
        self.publish();
        self.open_account();
    }

    /// Links another device, or registers one anew, which gives it a new registration ID.
    pub fn registers_device(&self, number: u8, registration_id: u32) {
        let made = (self.shared.time)();
        let mut server = self.shared.server();
        server
            .directory
            .register_device(self.account, number, registration_id, made);
    }

    /// Lists a device that holds another identity than the account's, as no honest server does.
    pub fn lists_a_device_of_another_identity(&self, number: u8, registration_id: u32) {
        let made = (self.shared.time)();
        let keys = IdentityKeyPair::generate(&mut random());
        let mut server = self.shared.server();
        server
            .directory
            .add_device(self.account, keys, number, registration_id, made);
    }

    pub fn removes_device(&self, number: u8) {
        self.shared
            .server()
            .directory
            .remove_device(self.account, number);
    }

    /// What every device of this account has read since this was last asked.
    ///
    /// # Panics
    /// When a device cannot read what was submitted to it.
    #[must_use]
    pub fn reads(&self) -> Vec<Received> {
        self.shared.server().directory.read(self.account)
    }

    fn open_account(&self) {
        let made = (self.shared.time)();
        let mut server = self.shared.server();
        server
            .directory
            .open(self.account, self.keys, THEIR_REGISTRATION_ID, made);
    }

    /// Starts a session from the keys the daemon uploaded, as a phone does before it first writes.
    ///
    /// # Panics
    /// When the daemon has uploaded none for `identity`.
    pub fn start_session(&mut self, account: AccountId, identity: OurIdentity) {
        let handed_out = self.shared.server().keys.hand_out(identity);
        let handed_out = handed_out.expect("the daemon has uploaded keys");
        let public = |bytes: &[u8]| PublicKey::deserialize(bytes).expect("a key");
        let one_time = handed_out
            .one_time
            .map(|key| (PreKeyId::from(key.number), public(&key.public_key)));
        let our_device = DeviceId::new(OUR_DEVICE).expect("a device");
        let bundle = PreKeyBundle::new(
            OUR_REGISTRATION_ID,
            our_device,
            one_time,
            SignedPreKeyId::from(handed_out.signed.number),
            public(&handed_out.signed.public_key),
            handed_out.signed.signature,
            KyberPreKeyId::from(handed_out.post_quantum.number),
            kem::PublicKey::deserialize(&handed_out.post_quantum.public_key).expect("a key"),
            handed_out.post_quantum.signature,
            IdentityKey::decode(our_identity().bytes()).expect("our key"),
        )
        .expect("a bundle");
        let name = match identity {
            OurIdentity::Account => account.to_string(),
            OurIdentity::Phone => format!("PNI:{account}"),
        };
        let to = ProtocolAddress::new(name, our_device);
        let from = self.address();
        let now = (self.shared.time)();
        {
            let mut server = self.shared.server();
            let store = &mut server.directory.device(self.account, 1).store;
            at_once(process_prekey_bundle(
                &to,
                &from,
                &mut store.session_store,
                &mut store.identity_store,
                &bundle,
                now,
                &mut random(),
            ))
            .expect("at once")
            .expect("a session");
        }
        self.conversation = Some(Conversation { to, identity });
    }

    fn address(&self) -> ProtocolAddress {
        let device = DeviceId::new(1).expect("a device");
        ProtocolAddress::new(self.account.to_string(), device)
    }

    /// Encrypts in the session what `content` gives for the time of sending.
    fn encrypted(&mut self, content: &[u8]) -> (CiphertextMessage, OurIdentity) {
        let from = self.address();
        let now = (self.shared.time)();
        let conversation = self.conversation.as_ref().expect("a session was started");
        let mut server = self.shared.server();
        let store = &mut server.directory.device(self.account, 1).store;
        let message = at_once(message_encrypt(
            content,
            &conversation.to,
            &from,
            &mut store.session_store,
            &mut store.identity_store,
            now,
            &mut random(),
        ))
        .expect("at once")
        .expect("encrypted");
        (message, conversation.identity)
    }

    /// Encrypts what `content` gives for the time of sending, and delivers it sealed, as Signal's
    /// apps send.
    ///
    /// # Panics
    /// When no session was started.
    pub fn seals(&mut self, content: impl FnOnce(u64) -> Vec<u8>) -> Vec<u8> {
        let sent = self.milliseconds_now();
        let (message, identity) = self.encrypted(&content(sent));
        let mut envelope = self.seal(
            &Certificate::Current,
            our_identity(),
            message.message_type(),
            message.serialize().to_vec(),
        );
        envelope.client_timestamp = Some(sent);
        addressed(&mut envelope, identity, &self.conversation_name());
        envelope.encode_to_vec()
    }

    /// A message written in the session.
    ///
    /// # Panics
    /// When no session was started.
    pub fn writes(&mut self, message: &Written) -> Vec<u8> {
        self.seals(|sent| message.encoded(sent))
    }

    /// The same without the seal, so that Signal's server names the sender.
    ///
    /// # Panics
    /// When no session was started.
    pub fn writes_openly(&mut self, message: &Written) -> Vec<u8> {
        self.sends_openly(1, |sent| message.encoded(sent))
    }

    /// Delivers what `content` gives for the time of sending, unsealed, as if from `device`.
    ///
    /// # Panics
    /// When no session was started.
    pub fn sends_openly(&mut self, device: u8, content: impl FnOnce(u64) -> Vec<u8>) -> Vec<u8> {
        let sent = self.milliseconds_now();
        let (encrypted, identity) = self.encrypted(&content(sent));
        let kind = match encrypted {
            CiphertextMessage::PreKeySignalMessage(_) => envelope::Type::PrekeyMessage,
            _ => envelope::Type::DoubleRatchet,
        };
        let content = encrypted.serialize().to_vec();
        let mut envelope = self.delivered(kind, content);
        envelope.source_service_id = Some(self.account.to_string());
        envelope.source_device_id = Some(u32::from(device));
        envelope.client_timestamp = Some(sent);
        addressed(&mut envelope, identity, &self.conversation_name());
        envelope.encode_to_vec()
    }

    /// A message that was damaged on its way, so that the daemon cannot read it.
    ///
    /// # Panics
    /// When no session was started.
    pub fn writes_damaged(&mut self, message: &Written) -> Vec<u8> {
        let sent = self.milliseconds_now();
        let (encrypted, identity) = self.encrypted(&message.encoded(sent));
        // The last byte of the authentication code, so that the message still parses.
        let mut content = encrypted.serialize().to_vec();
        let end = match &encrypted {
            CiphertextMessage::PreKeySignalMessage(first) => {
                let within = first.message().serialized();
                let start = content
                    .windows(within.len())
                    .position(|window| window == within)
                    .expect("within");
                start + within.len()
            }
            _ => content.len(),
        };
        content[end - 1] ^= 1;
        let mut envelope = self.seal(
            &Certificate::Current,
            our_identity(),
            encrypted.message_type(),
            content,
        );
        envelope.client_timestamp = Some(sent);
        addressed(&mut envelope, identity, &self.conversation_name());
        envelope.encode_to_vec()
    }

    /// What each device of this account was asked to send again since this was last asked, and
    /// which device was asked.
    #[must_use]
    pub fn asked_again(&self) -> Vec<(u8, RetryRequest)> {
        self.shared.server().directory.asked(self.account)
    }

    /// How the last message the daemon sent its first device was encrypted.
    #[must_use]
    pub fn last_delivered_kind(&self) -> Option<MessageKind> {
        let delivered = self.shared.server().directory.last_delivered(self.account);
        delivered.map(|(_, kind, _)| kind)
    }

    /// Says that it could not read the last thing the daemon sent it, in a request that names the
    /// session that was in.
    ///
    /// # Panics
    /// When nothing was delivered to it.
    #[must_use]
    pub fn asks_to_have_the_last_again(&self) -> Vec<u8> {
        let delivered = self.shared.server().directory.last_delivered(self.account);
        let (sent, kind, content) = delivered.expect("something was delivered");
        let ours = sig_comm_core::account::DeviceId::new(OUR_DEVICE).expect("a device");
        let request = retry_request(&content, Form::Session(kind), sent, ours).expect("a request");
        self.unsealed(envelope::Type::PlaintextContent, request)
    }

    /// A message to a whole group that nobody could read.
    #[must_use]
    pub fn writes_to_a_group(&self) -> Vec<u8> {
        self.seal(
            &Certificate::Current,
            our_identity(),
            CiphertextMessageType::SenderKey,
            vec![3; 64],
        )
        .encode_to_vec()
    }

    /// Gives the daemon the key of what this device writes to groups, in their session.
    ///
    /// # Panics
    /// When no session was started.
    pub fn gives_its_group_key(&mut self) -> Vec<u8> {
        let from = self.address();
        let key = {
            let mut server = self.shared.server();
            let store = &mut server.directory.device(self.account, 1).store;
            at_once(create_sender_key_distribution_message(
                &from,
                DISTRIBUTION,
                &mut store.sender_key_store,
                &mut random(),
            ))
            .expect("at once")
            .expect("a key")
        };
        self.seals(|_| sender_key(key.serialized()))
    }

    /// A message to a group, encrypted with the key this device gave.
    ///
    /// # Panics
    /// When the key was not given first.
    #[must_use]
    pub fn writes_in_group(&mut self, message: &Written) -> Vec<u8> {
        let from = self.address();
        let sent = self.milliseconds_now();
        let content = {
            let mut server = self.shared.server();
            let store = &mut server.directory.device(self.account, 1).store;
            at_once(group_encrypt(
                &mut store.sender_key_store,
                &from,
                DISTRIBUTION,
                &message.encoded(sent),
                &mut random(),
            ))
            .expect("at once")
            .expect("encrypted")
        };
        let mut envelope = self.seal(
            &Certificate::Current,
            our_identity(),
            CiphertextMessageType::SenderKey,
            content.serialized().to_vec(),
        );
        envelope.client_timestamp = Some(sent);
        envelope.encode_to_vec()
    }

    fn conversation_name(&self) -> String {
        let name = |conversation: &Conversation| conversation.to.name().to_owned();
        self.conversation.as_ref().map_or_else(String::new, name)
    }

    fn milliseconds_now(&self) -> u64 {
        let since_1970 = (self.shared.time)()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970");
        u64::try_from(since_1970.as_millis()).expect("a time")
    }

    fn publish(&mut self) {
        let identity = self.identity();
        let mut server = self.shared.server();
        server
            .identities
            .retain(|(known, _)| *known != self.account);
        server.identities.push((self.account, identity));
    }

    #[must_use]
    pub fn sealed_message(&self) -> Vec<u8> {
        self.sealed(&Certificate::Current, our_identity())
    }

    /// A sealed message whose certificate names `number` as the sender's.
    #[must_use]
    pub fn sealed_message_with_number(&self, number: &str) -> Vec<u8> {
        self.sealed(&Certificate::Numbered(number), our_identity())
    }

    #[must_use]
    pub fn sealed_with_expired_certificate(&self) -> Vec<u8> {
        self.sealed(&Certificate::Expired, our_identity())
    }

    #[must_use]
    pub fn sealed_by_another_server(&self) -> Vec<u8> {
        self.sealed(&Certificate::FromAnotherServer, our_identity())
    }

    /// Sealed for an account that is not the daemon's.
    #[must_use]
    pub fn sealed_for(&self, recipient: Identity) -> Vec<u8> {
        self.sealed(&Certificate::Current, recipient)
    }

    #[must_use]
    pub fn sealed_without_a_time(&self) -> Vec<u8> {
        let sealed = self.sealed_message();
        let mut envelope = Envelope::decode(sealed.as_slice()).expect("an envelope");
        envelope.server_timestamp = None;
        envelope.encode_to_vec()
    }

    /// An unsealed message that starts a session, and so carries the sender's identity.
    #[must_use]
    pub fn first_message(&self) -> Vec<u8> {
        let mut rng = random();
        let message = PreKeySignalMessage::new(
            MESSAGE_VERSION,
            1,
            None,
            SignedPreKeyId::from(1),
            Some(KyberPayload::new(
                KyberPreKeyId::from(1),
                vec![0; 32].into_boxed_slice(),
            )),
            KeyPair::generate(&mut rng).public_key,
            *self.keys.identity_key(),
            self.ratchet_message(),
        )
        .expect("a message");
        self.unsealed(envelope::Type::PrekeyMessage, message.serialized().to_vec())
    }

    /// An unsealed message within a session.
    #[must_use]
    pub fn later_message(&self) -> Vec<u8> {
        let content = self.ratchet_message().serialized().to_vec();
        self.unsealed(envelope::Type::DoubleRatchet, content)
    }

    #[must_use]
    pub fn decryption_error(&self) -> Vec<u8> {
        self.unsealed(envelope::Type::PlaintextContent, vec![0xc0, 0])
    }

    /// Asks to have a message sent again that this device says it could not read.
    ///
    /// # Panics
    /// When no request can be made of it.
    #[must_use]
    pub fn asks_for_a_resend(&self) -> Vec<u8> {
        // Any message gives a request its form. Which one it names does not matter here.
        let unread = self.ratchet_message().serialized().to_vec();
        let ours = sig_comm_core::account::DeviceId::new(1).expect("a device");
        let sent = self.milliseconds_now();
        let request = retry_request(&unread, Form::Session(MessageKind::InSession), sent, ours);
        self.unsealed(
            envelope::Type::PlaintextContent,
            request.expect("a request"),
        )
    }

    #[must_use]
    pub fn delivery_receipt(&self) -> Vec<u8> {
        self.unsealed(envelope::Type::ServerDeliveryReceipt, Vec::new())
    }

    #[must_use]
    pub fn message_from_a_phone_number_identity(&self) -> Vec<u8> {
        let message = self.later_message();
        let mut envelope = Envelope::decode(message.as_slice()).expect("an envelope");
        let account = envelope.source_service_id.expect("a source");
        envelope.source_service_id = Some(format!("PNI:{account}"));
        envelope.encode_to_vec()
    }

    fn ratchet_message(&self) -> SignalMessage {
        let ratchet = KeyPair::generate(&mut random()).public_key;
        let ours = IdentityKey::decode(our_identity().bytes()).expect("our key");
        SignalMessage::new(
            MESSAGE_VERSION,
            &[0; 32],
            None,
            ratchet,
            0,
            0,
            b"not readable",
            self.keys.identity_key(),
            &ours,
            &[],
        )
        .expect("a message")
    }

    fn delivered(&self, kind: envelope::Type, content: Vec<u8>) -> Envelope {
        let milliseconds = self.milliseconds_now();
        let server_id: [u8; 16] = random().random();
        Envelope {
            r#type: Some(kind.into()),
            client_timestamp: Some(milliseconds),
            server_timestamp: Some(milliseconds),
            server_guid_binary: Some(server_id.to_vec()),
            content: Some(content),
            ..Envelope::default()
        }
    }

    fn unsealed(&self, kind: envelope::Type, content: Vec<u8>) -> Vec<u8> {
        let mut envelope = self.delivered(kind, content);
        envelope.source_service_id = Some(self.account.to_string());
        envelope.source_device_id = Some(1);
        envelope.encode_to_vec()
    }

    fn sealed(&self, certificate: &Certificate<'_>, recipient: Identity) -> Vec<u8> {
        let content = self.ratchet_message().serialized().to_vec();
        self.seal(
            certificate,
            recipient,
            CiphertextMessageType::Whisper,
            content,
        )
        .encode_to_vec()
    }

    fn seal(
        &self,
        certificate: &Certificate<'_>,
        recipient: Identity,
        kind: CiphertextMessageType,
        content: Vec<u8>,
    ) -> Envelope {
        let mut rng = random();
        let another_server = TrustChain::new();
        let trust = match certificate {
            Certificate::FromAnotherServer => &another_server,
            Certificate::Current | Certificate::Numbered(_) | Certificate::Expired => {
                &self.shared.trust
            }
        };
        let now = self
            .delivered(envelope::Type::UnidentifiedSender, Vec::new())
            .server_timestamp
            .expect("a time");
        let lifetime = u64::try_from(CERTIFICATE_LIFETIME.as_millis()).expect("a lifetime");
        let expiration = match certificate {
            Certificate::Expired => now.saturating_sub(1),
            Certificate::Current | Certificate::Numbered(_) | Certificate::FromAnotherServer => {
                now + lifetime
            }
        };
        let device = DeviceId::new(1).expect("a device");
        let number = match certificate {
            Certificate::Numbered(number) => Some((*number).to_owned()),
            _ => None,
        };
        let sender = SenderCertificate::new(
            self.account.to_string(),
            number,
            *self.keys.public_key(),
            device,
            Timestamp::from_epoch_millis(expiration),
            trust.certificate.clone(),
            &trust.server.private_key,
            &mut rng,
        )
        .expect("a certificate");
        let message = UnidentifiedSenderMessageContent::new(
            kind,
            sender,
            content,
            ContentHint::Default,
            None,
        )
        .expect("content");

        let destination = ProtocolAddress::new("recipient".to_owned(), device);
        let recipient = IdentityKey::decode(recipient.bytes()).expect("a key");
        let mut keys = InMemIdentityKeyStore::new(self.keys, 0);
        at_once(keys.save_identity(&destination, &recipient))
            .expect("at once")
            .expect("saved");
        let sealed = at_once(sealed_sender_encrypt_from_usmc(
            &destination,
            &message,
            &keys,
            &mut rng,
        ))
        .expect("at once")
        .expect("sealed");
        self.delivered(envelope::Type::UnidentifiedSender, sealed)
    }
}

/// Signal's server names the phone number's ID when a message was written to it.
fn addressed(envelope: &mut Envelope, identity: OurIdentity, name: &str) {
    if identity == OurIdentity::Phone {
        envelope.destination_service_id = Some(name.to_owned());
    }
}
