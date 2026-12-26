//! The simulated server's side of sending: the devices of each account, what is needed to start a
//! session with each of them, and what was submitted to them, which each device reads with Signal's
//! library.

use std::collections::VecDeque;
use std::fmt;
use std::time::{Duration, Instant, SystemTime};

use libsignal_protocol::{
    CiphertextMessage, DeviceId as SignalDeviceId, GenericSignedPreKey, IdentityKey,
    IdentityKeyPair, InMemSignalProtocolStore, KeyPair, KyberPreKeyId, KyberPreKeyRecord,
    KyberPreKeyStore, PreKeyId, PreKeyRecord, PreKeySignalMessage, PreKeyStore, ProtocolAddress,
    ServiceId, SignalMessage, SignedPreKeyId, SignedPreKeyRecord, SignedPreKeyStore, Timestamp,
    kem, message_decrypt,
};
use prost::Message;
use rand::TryRngCore as _;
use sig_comm_core::account::DeviceId;
use sig_comm_core::formatting::StyleRange;
use sig_comm_core::key_supply::{DeviceBundle, PublicPreKey, SignedPublicKey};
use sig_comm_core::link::AccountId;
use sig_comm_core::send_state::Quoted;
use sig_comm_core::submission::{DeviceLookupFailure, MessageKind, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;

use crate::content::unpad;
use crate::proto::{Content, DataMessage, content, sync_message};
use crate::sender::{at_once, identity_of};
use crate::sessions::{RetryRequest, read_retry_request};
use crate::styles::styles_among;

const ONE_TIME_KEY: u32 = 1;
const SIGNED_KEY: u32 = 2;
const POST_QUANTUM_KEY: u32 = 3;

fn random() -> impl rand::Rng + rand::CryptoRng {
    rand::rngs::OsRng.unwrap_err()
}

/// One submission as it reached one device.
#[derive(Debug, Clone)]
struct Delivered {
    from: (AccountId, DeviceId),
    sent_milliseconds: u64,
    kind: MessageKind,
    content: Vec<u8>,
}

/// What a device read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The device that read it.
    pub device: u8,
    /// The time the message carries, which is the time it was submitted with.
    pub sent_milliseconds: u64,
    /// For a copy from another device of the account, whom the message it copies was sent to.
    pub copy_of_message_to: Option<AccountId>,
    pub text: String,
    pub timer_version: Option<u32>,
    pub quoted: Option<Quoted>,
    pub styles: Vec<StyleRange>,
    /// The phone number's ID and the signature that ties it to the sender, as a first reply to a
    /// number carries them.
    pub phone_link: Option<(Vec<u8>, Vec<u8>)>,
    /// The master key and revision of the group it says it was written in.
    pub group: Option<(Vec<u8>, u32)>,
}

/// The message in `content`, and for a copy of one sent to another whom that was.
fn message_in(content: content::Content) -> Option<(Option<AccountId>, DataMessage)> {
    let sync = match content {
        content::Content::DataMessage(message) => return Some((None, message)),
        content::Content::SyncMessage(sync) => sync,
        _ => return None,
    };
    let Some(sync_message::Content::Sent(sent)) = sync.content else {
        return None;
    };
    let message = sent.message?;
    // One time for one message.
    (sent.timestamp == message.timestamp).then_some(())?;
    // A copy to a group names no account that it was written to.
    let to = if let Some(written) = sent.destination_service_id.as_deref() {
        let id = ServiceId::parse_from_service_id_string(written)?;
        Some(AccountId::from_bytes(id.raw_uuid().into_bytes()))
    } else {
        message.group_v2.as_ref()?;
        None
    };
    Some((to, message))
}

/// One device, with its keys and sessions.
pub(super) struct Device {
    pub(super) number: u8,
    registration_id: u32,
    pub(super) store: InMemSignalProtocolStore,
    /// What a sender is handed to start a session.
    bundle: DeviceBundle,
    inbox: Vec<Delivered>,
    /// What this device was asked to send again.
    asked: Vec<RetryRequest>,
    /// The last thing delivered to it, which it can claim not to have been able to read.
    last: Option<Delivered>,
}

fn signed_by(keys: IdentityKeyPair, public_key: &[u8]) -> Vec<u8> {
    keys.private_key()
        .calculate_signature(public_key, &mut random())
        .expect("signed")
        .into_vec()
}

impl Device {
    pub(super) fn new(
        keys: IdentityKeyPair,
        number: u8,
        registration_id: u32,
        made: SystemTime,
    ) -> Self {
        let since_1970 = made
            .duration_since(SystemTime::UNIX_EPOCH)
            .expect("after 1970");
        let made =
            Timestamp::from_epoch_millis(u64::try_from(since_1970.as_millis()).expect("a time"));
        let mut store = InMemSignalProtocolStore::new(keys, registration_id).expect("a store");

        let one_time = KeyPair::generate(&mut random());
        let record = PreKeyRecord::new(PreKeyId::from(ONE_TIME_KEY), &one_time);
        at_once(
            store
                .pre_key_store
                .save_pre_key(PreKeyId::from(ONE_TIME_KEY), &record),
        )
        .expect("at once")
        .expect("saved");

        let signed = KeyPair::generate(&mut random());
        let signed_public = signed.public_key.serialize().to_vec();
        let signature = signed_by(keys, &signed_public);
        let id = SignedPreKeyId::from(SIGNED_KEY);
        let record = SignedPreKeyRecord::new(id, made, &signed, &signature);
        at_once(store.signed_pre_key_store.save_signed_pre_key(id, &record))
            .expect("at once")
            .expect("saved");
        let signed = SignedPublicKey {
            number: SIGNED_KEY,
            public_key: signed_public,
            signature,
        };

        let pair = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut random());
        let public_key = pair.public_key.serialize().into_vec();
        let signature = signed_by(keys, &public_key);
        let id = KyberPreKeyId::from(POST_QUANTUM_KEY);
        let record = KyberPreKeyRecord::new(id, made, &pair, &signature);
        at_once(store.kyber_pre_key_store.save_kyber_pre_key(id, &record))
            .expect("at once")
            .expect("saved");

        let bundle = DeviceBundle {
            device: DeviceId::new(number).expect("a device"),
            registration_id,
            identity: identity_of(keys.identity_key().public_key()).expect("an identity"),
            signed,
            one_time: Some(PublicPreKey {
                number: ONE_TIME_KEY,
                public_key: one_time.public_key.serialize().to_vec(),
            }),
            post_quantum: SignedPublicKey {
                number: POST_QUANTUM_KEY,
                public_key,
                signature,
            },
        };
        Self {
            number,
            registration_id,
            store,
            bundle,
            inbox: Vec::new(),
            asked: Vec::new(),
            last: None,
        }
    }

    /// The one-time key is handed out once.
    fn hand_out(&mut self) -> DeviceBundle {
        let bundle = self.bundle.clone();
        self.bundle.one_time = None;
        bundle
    }

    fn read(&mut self, account: AccountId, delivered: &Delivered) -> Received {
        let message = match delivered.kind {
            MessageKind::FirstInSession => {
                PreKeySignalMessage::try_from(delivered.content.as_slice())
                    .map(CiphertextMessage::PreKeySignalMessage)
            }
            MessageKind::InSession | MessageKind::Unencrypted => {
                SignalMessage::try_from(delivered.content.as_slice())
                    .map(CiphertextMessage::SignalMessage)
            }
        }
        .expect("a message of the kind it is named as");
        let address = |account: AccountId, device: u8| {
            let device = SignalDeviceId::new(device).expect("a device");
            ProtocolAddress::new(account.to_string(), device)
        };
        let (from, from_device) = delivered.from;
        let plaintext = at_once(message_decrypt(
            &message,
            &address(from, from_device.number()),
            &address(account, self.number),
            &mut self.store.session_store,
            &mut self.store.identity_store,
            &mut self.store.pre_key_store,
            &self.store.signed_pre_key_store,
            &mut self.store.kyber_pre_key_store,
            &mut random(),
        ))
        .expect("at once")
        .expect("this device can read it");
        let decoded = unpad(&plaintext)
            .and_then(|bytes| Content::decode(bytes).ok())
            .expect("content as Signal's apps write it");
        let phone_link = decoded
            .pni_signature_message
            .and_then(|link| Some((link.pni?, link.signature?)));
        let (copy_of_message_to, message) = decoded
            .content
            .and_then(message_in)
            .expect("a message, or the copy of one");
        let sent_milliseconds = message.timestamp.expect("a time");
        // A copy is submitted with the time of what it copies.
        assert_eq!(sent_milliseconds, delivered.sent_milliseconds);
        let quoted = message.quote.map(|quote| {
            // Nothing of what is quoted is repeated.
            assert_eq!(quote.text, None);
            let author = quote.author_aci_binary.expect("an author");
            Quoted {
                author: AccountId::from_bytes(author.try_into().expect("16 bytes")),
                sent_milliseconds: quote.id.expect("a time"),
            }
        });
        Received {
            styles: styles_among(&message.body_ranges),
            quoted,
            device: self.number,
            sent_milliseconds,
            copy_of_message_to,
            text: message.body.expect("a text"),
            timer_version: message.expire_timer_version,
            phone_link,
            group: message
                .group_v2
                .and_then(|group| Some((group.master_key?, group.revision?))),
        }
    }
}

struct Account {
    id: AccountId,
    keys: IdentityKeyPair,
    devices: Vec<Device>,
}

/// Every account with devices, and how submissions to them are to be answered.
#[derive(Default)]
pub(super) struct Directory {
    accounts: Vec<Account>,
    /// The device the open connection belongs to.
    pub(super) sender: Option<(AccountId, DeviceId)>,
    /// Answers that take nothing, given before anything else is looked at.
    pub(super) refusals: VecDeque<SubmissionAnswer>,
    pub(super) lookup_failures: VecDeque<DeviceLookupFailure>,
    pub(super) loses_next_answer: bool,
    pub(super) answer_delay: Duration,
    /// When each submission to another account reached the server.
    pub(super) submitted: Vec<Instant>,
    /// Those to the sender's own account, which carry copies.
    pub(super) copies: usize,
    pub(super) lookups: usize,
}

impl fmt::Debug for Directory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Directory")
            .field("accounts", &self.accounts.len())
            .finish_non_exhaustive()
    }
}

impl Directory {
    /// Creates the account anew, with its first device.
    pub(super) fn open(
        &mut self,
        id: AccountId,
        keys: IdentityKeyPair,
        registration_id: u32,
        made: SystemTime,
    ) {
        self.accounts.retain(|account| account.id != id);
        self.accounts.push(Account {
            id,
            keys,
            devices: vec![Device::new(keys, 1, registration_id, made)],
        });
    }

    fn account(&mut self, id: AccountId) -> Option<&mut Account> {
        self.accounts.iter_mut().find(|account| account.id == id)
    }

    /// The device of `account` with this number, which must exist.
    pub(super) fn device(&mut self, account: AccountId, number: u8) -> &mut Device {
        self.account(account)
            .and_then(|account| {
                account
                    .devices
                    .iter_mut()
                    .find(|device| device.number == number)
            })
            .expect("such a device")
    }

    /// Adds a device, or replaces the one with this number as a new registration does.
    pub(super) fn register_device(
        &mut self,
        id: AccountId,
        number: u8,
        registration_id: u32,
        made: SystemTime,
    ) {
        let keys = self.account(id).expect("such an account").keys;
        self.add_device(id, keys, number, registration_id, made);
    }

    /// Lists a device under `keys`, in place of one with the same number.
    pub(super) fn add_device(
        &mut self,
        id: AccountId,
        keys: IdentityKeyPair,
        number: u8,
        registration_id: u32,
        made: SystemTime,
    ) {
        let account = self.account(id).expect("such an account");
        account.devices.retain(|device| device.number != number);
        let device = Device::new(keys, number, registration_id, made);
        account.devices.push(device);
        account.devices.sort_by_key(|device| device.number);
    }

    pub(super) fn remove_device(&mut self, id: AccountId, number: u8) {
        let account = self.account(id).expect("such an account");
        account.devices.retain(|device| device.number != number);
    }

    /// What every device of the account read since this was last asked.
    pub(super) fn read(&mut self, id: AccountId) -> Vec<Received> {
        let account = self.account(id).expect("such an account");
        let mut read = Vec::new();
        for device in &mut account.devices {
            for delivered in std::mem::take(&mut device.inbox) {
                read.push(device.read(id, &delivered));
            }
        }
        read
    }

    /// The keys of every device, the sender's own included, as Signal lists them.
    pub(super) fn device_keys(
        &mut self,
        id: AccountId,
        made: SystemTime,
    ) -> Result<Vec<DeviceBundle>, DeviceLookupFailure> {
        self.lookups += 1;
        if let Some(failure) = self.lookup_failures.pop_front() {
            return Err(failure);
        }
        let own = self.sender.filter(|(sender, _)| *sender == id);
        let account = self.account(id).ok_or(DeviceLookupFailure::NoSuchAccount)?;
        let mut bundles: Vec<DeviceBundle> =
            account.devices.iter_mut().map(Device::hand_out).collect();
        if let Some((_, device)) = own {
            bundles.push(Device::new(account.keys, device.number(), 1, made).bundle);
        }
        Ok(bundles)
    }

    /// Takes the submission for every device it names, or refuses it as a whole.
    pub(super) fn submit(&mut self, submission: &Submission) -> SubmissionAnswer {
        let sender = self.sender.expect("a connection");
        if submission.destination == sender.0 {
            self.copies += 1;
        } else {
            self.submitted.push(Instant::now());
        }
        if let Some(refusal) = self.refusals.pop_front() {
            return refusal;
        }
        let Some(account) = self.account(submission.destination) else {
            return SubmissionAnswer::NoSuchAccount;
        };
        // A device does not write to itself.
        let is_expected =
            |number: u8| (submission.destination, number) != (sender.0, sender.1.number());
        let named = |number: u8| {
            submission
                .messages
                .iter()
                .find(|message| message.device.number() == number)
        };
        let devices = |numbers: Vec<u8>| numbers.into_iter().filter_map(DeviceId::new).collect();
        let listed: Vec<&Device> = account
            .devices
            .iter()
            .filter(|device| is_expected(device.number))
            .collect();
        let missing: Vec<u8> = listed
            .iter()
            .filter(|device| named(device.number).is_none())
            .map(|device| device.number)
            .collect();
        let stale: Vec<u8> = listed
            .iter()
            .filter(|device| {
                named(device.number)
                    .is_some_and(|message| message.registration_id != device.registration_id)
            })
            .map(|device| device.number)
            .collect();
        let extra: Vec<u8> = submission
            .messages
            .iter()
            .map(|message| message.device.number())
            .filter(|number| !listed.iter().any(|device| device.number == *number))
            .collect();
        if !(missing.is_empty() && extra.is_empty() && stale.is_empty()) {
            return SubmissionAnswer::DevicesChanged {
                missing: devices(missing),
                extra: devices(extra),
                stale: devices(stale),
            };
        }
        for message in &submission.messages {
            let number = message.device.number();
            let Some(device) = account.devices.iter_mut().find(|d| d.number == number) else {
                continue;
            };
            if message.kind == MessageKind::Unencrypted {
                let asked = read_retry_request(&message.content);
                device.asked.push(asked.expect("a request to send again"));
                continue;
            }
            let delivered = Delivered {
                from: sender,
                sent_milliseconds: submission.sent_milliseconds,
                kind: message.kind,
                content: message.content.clone(),
            };
            device.last = Some(delivered.clone());
            device.inbox.push(delivered);
        }
        if std::mem::take(&mut self.loses_next_answer) {
            return SubmissionAnswer::InDoubt;
        }
        SubmissionAnswer::Accepted
    }
}

/// Whether `signature` shows that the holder of `phone_number_identity` vouches for `account_identity`.
///
/// # Panics
/// When either is not an identity.
#[must_use]
pub fn is_phone_link(
    phone_number_identity: &[u8],
    account_identity: &[u8],
    signature: &[u8],
) -> bool {
    let key = |bytes: &[u8]| IdentityKey::decode(bytes).expect("an identity");
    key(phone_number_identity)
        .verify_alternate_identity(&key(account_identity), signature)
        .expect("checked")
}

impl Directory {
    /// What each device of `id` was asked to send again since this was last asked.
    pub(super) fn asked(&mut self, id: AccountId) -> Vec<(u8, RetryRequest)> {
        let devices = self.account(id).map(|account| &mut account.devices);
        devices
            .into_iter()
            .flatten()
            .flat_map(|device| {
                let number = device.number;
                device.asked.drain(..).map(move |asked| (number, asked))
            })
            .collect()
    }

    /// The last thing delivered to the first device of `id`: when it was sent, how it was
    /// encrypted and what it was.
    pub(super) fn last_delivered(&mut self, id: AccountId) -> Option<(u64, MessageKind, Vec<u8>)> {
        let last = self.device(id, 1).last.clone()?;
        Some((last.sent_milliseconds, last.kind, last.content))
    }
}
