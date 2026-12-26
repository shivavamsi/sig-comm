//! Sessions with other devices. Signal's library runs the protocol, on the records of one link.
//!
//! A step must run inside one change of the stored data that is kept only when the step succeeds:
//! the library writes some records before it finds that a message cannot be accepted.

use std::cell::{Cell, RefCell};
use std::time::SystemTime;

use async_trait::async_trait;
use libsignal_protocol::{
    CiphertextMessage, CiphertextMessageType, DecryptionErrorMessage, DeviceId as SignalDeviceId,
    Direction, GenericSignedPreKey, IdentityChange, IdentityKey, IdentityKeyPair, IdentityKeyStore,
    KyberPreKeyId, KyberPreKeyRecord, KyberPreKeyStore, PlaintextContent, PreKeyBundle, PreKeyId,
    PreKeyRecord, PreKeySignalMessage, PreKeyStore, ProtocolAddress, PublicKey,
    SenderKeyDistributionMessage, SenderKeyRecord, SenderKeyStore, SessionRecord, SessionStore,
    SessionUsabilityRequirements, SignalMessage, SignalProtocolError, SignedPreKeyId,
    SignedPreKeyRecord, SignedPreKeyStore, Timestamp,
    extract_decryption_error_message_from_serialized_content, group_decrypt, kem, message_decrypt,
    message_encrypt, process_prekey_bundle, process_sender_key_distribution_message,
};
use rand::TryRngCore as _;
use sig_comm_core::account::DeviceId;
use sig_comm_core::key_supply::DeviceBundle;
use sig_comm_core::limits::{MAXIMUM_LAST_RESORT_USES, MAXIMUM_SESSION_RECORD_BYTES};
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_error::{ProtocolFailure, StepFailure};
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, PeerDevice, ProtocolRecords, RecordKey, RecordsFailure,
};
use sig_comm_core::submission::DeviceMessage;
pub use sig_comm_core::submission::MessageKind;
use sig_comm_core::trust::Identity;
use uuid::Uuid;

use crate::envelope::Form;
use crate::key_upload::one_time_record;
use crate::sender::at_once;

/// One first message that used a last resort key: the signed key's number and its base key.
const SEEN_BYTES: usize = 4 + 33;

/// The side of a conversation that is ours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Us {
    pub identity: OurIdentity,
    /// The account's ID, or the phone number's ID when `identity` says so.
    pub account: AccountId,
    pub device: DeviceId,
}

/// The device on the other side, and the only identity it may present.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Peer {
    pub device: PeerDevice,
    pub identity: Identity,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encrypted {
    pub kind: MessageKind,
    pub content: Vec<u8>,
}

/// What another device says it could not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryRequest {
    /// The device of ours that sent the unread message.
    pub device: Option<DeviceId>,
    /// Names the session the unread message was sent in.
    pub ratchet_key: Option<Vec<u8>>,
}

fn random() -> impl rand::Rng + rand::CryptoRng {
    rand::rngs::OsRng.unwrap_err()
}

fn address(account: &str, device: DeviceId) -> Result<ProtocolAddress, ProtocolFailure> {
    let device =
        SignalDeviceId::new(device.number()).map_err(|_cause| ProtocolFailure::Malformed)?;
    Ok(ProtocolAddress::new(account.to_owned(), device))
}

impl Us {
    fn address(self) -> Result<ProtocolAddress, ProtocolFailure> {
        match self.identity {
            OurIdentity::Account => address(&self.account.to_string(), self.device),
            // Signal writes the phone number's ID with its kind, and senders bind to that text.
            OurIdentity::Phone => address(&format!("PNI:{}", self.account), self.device),
        }
    }
}

impl Peer {
    fn address(self) -> Result<ProtocolAddress, ProtocolFailure> {
        address(&self.device.account.to_string(), self.device.device)
    }
}

/// What a failure of the library says about the message, when our own records did not fail.
fn classified(error: &SignalProtocolError) -> ProtocolFailure {
    match error {
        SignalProtocolError::DuplicatedMessage(..) => ProtocolFailure::Duplicate,
        SignalProtocolError::UntrustedIdentity(_) => ProtocolFailure::ChangedIdentity,
        SignalProtocolError::SessionNotFound(_)
        | SignalProtocolError::InvalidSessionStructure(_)
        | SignalProtocolError::InvalidPreKeyId
        | SignalProtocolError::InvalidSignedPreKeyId
        | SignalProtocolError::InvalidKyberPreKeyId
        | SignalProtocolError::InvalidMessage(..)
        | SignalProtocolError::NoSenderKeyState { .. }
        | SignalProtocolError::InvalidSenderKeySession { .. } => ProtocolFailure::Repairable,
        _ => ProtocolFailure::Malformed,
    }
}

/// The records, shared by the several stores the library asks for.
struct Shared<'records> {
    records: RefCell<&'records mut dyn ProtocolRecords>,
    has_failed: Cell<bool>,
    identity: OurIdentity,
}

impl<'records> Shared<'records> {
    fn new(records: &'records mut dyn ProtocolRecords, identity: OurIdentity) -> Self {
        Self {
            records: RefCell::new(records),
            has_failed: Cell::new(false),
            identity,
        }
    }

    /// Remembers that the records failed, which the library must not hide.
    fn noted<T>(&self, outcome: Result<T, RecordsFailure>) -> Result<T, SignalProtocolError> {
        outcome.map_err(|_failure: RecordsFailure| {
            self.has_failed.set(true);
            SignalProtocolError::InvalidState("records", "not read or written".to_owned())
        })
    }

    fn read(&self, key: RecordKey) -> Result<Option<Vec<u8>>, SignalProtocolError> {
        let outcome = self.records.borrow().record(key);
        self.noted(outcome)
    }

    fn write(&self, key: RecordKey, content: &[u8]) -> Result<(), SignalProtocolError> {
        let outcome = self.records.borrow_mut().save(key, content);
        self.noted(outcome)
    }

    fn delete(&self, key: RecordKey) -> Result<(), SignalProtocolError> {
        let outcome = self.records.borrow_mut().remove(key);
        self.noted(outcome)
    }

    /// A record that every linked account has.
    fn own<T>(
        &self,
        key: RecordKey,
        read: impl Fn(&[u8]) -> Option<T>,
    ) -> Result<T, SignalProtocolError> {
        let found = self.read(key)?.and_then(|content| read(&content));
        self.noted(found.ok_or(RecordsFailure))
    }

    fn one_of_ours(
        &self,
        kind: KeyKind,
        number: u32,
    ) -> Result<Option<Vec<u8>>, SignalProtocolError> {
        self.read(RecordKey::Key(self.identity, kind, number))
    }

    fn finish<T>(&self, outcome: Option<Result<T, SignalProtocolError>>) -> Result<T, StepFailure> {
        if self.has_failed.get() {
            return Err(StepFailure::Records(RecordsFailure));
        }
        match outcome {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) => Err(StepFailure::Protocol(classified(&error))),
            // Nothing here has to wait.
            None => Err(StepFailure::Records(RecordsFailure)),
        }
    }
}

struct Sessions<'shared, 'records>(&'shared Shared<'records>, ProtocolAddress, PeerDevice);

impl Sessions<'_, '_> {
    fn key(&self, address: &ProtocolAddress) -> Result<RecordKey, SignalProtocolError> {
        if *address != self.1 {
            return Err(SignalProtocolError::InvalidArgument(
                "a session with another device".to_owned(),
            ));
        }
        Ok(RecordKey::Session(self.0.identity, self.2))
    }
}

#[async_trait(?Send)]
impl SessionStore for Sessions<'_, '_> {
    async fn load_session(
        &self,
        address: &ProtocolAddress,
    ) -> Result<Option<SessionRecord>, SignalProtocolError> {
        match self.0.read(self.key(address)?)? {
            Some(content) => SessionRecord::deserialize(&content).map(Some),
            None => Ok(None),
        }
    }

    async fn store_session(
        &mut self,
        address: &ProtocolAddress,
        record: &SessionRecord,
    ) -> Result<(), SignalProtocolError> {
        let key = self.key(address)?;
        let content = record.serialize()?;
        // The library offers no way to trim a session, so one that has grown too large goes.
        if content.len() > MAXIMUM_SESSION_RECORD_BYTES {
            return self.0.delete(key);
        }
        self.0.write(key, &content)
    }
}

/// The keys one device writes to groups with.
struct SenderKeys<'shared, 'records>(&'shared Shared<'records>, ProtocolAddress, PeerDevice);

impl SenderKeys<'_, '_> {
    fn key(
        &self,
        address: &ProtocolAddress,
        distribution: Uuid,
    ) -> Result<RecordKey, SignalProtocolError> {
        if *address != self.1 {
            return Err(SignalProtocolError::InvalidArgument(
                "a key of another device".to_owned(),
            ));
        }
        Ok(RecordKey::SenderKey(self.2, distribution.into_bytes()))
    }
}

#[async_trait(?Send)]
impl SenderKeyStore for SenderKeys<'_, '_> {
    async fn store_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        distribution_id: Uuid,
        record: &SenderKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        let key = self.key(sender, distribution_id)?;
        let content = record.serialize()?;
        // As with a session, one that has grown too large goes, and is asked for again.
        if content.len() > MAXIMUM_SESSION_RECORD_BYTES {
            return self.0.delete(key);
        }
        self.0.write(key, &content)
    }

    async fn load_sender_key(
        &mut self,
        sender: &ProtocolAddress,
        distribution_id: Uuid,
    ) -> Result<Option<SenderKeyRecord>, SignalProtocolError> {
        match self.0.read(self.key(sender, distribution_id)?)? {
            Some(content) => SenderKeyRecord::deserialize(&content).map(Some),
            None => Ok(None),
        }
    }
}

/// Only the pinned identity of the device at the other end is trusted. Nothing is learned here.
struct Identities<'shared, 'records> {
    shared: &'shared Shared<'records>,
    peer: ProtocolAddress,
    trusted: Identity,
}

#[async_trait(?Send)]
impl IdentityKeyStore for Identities<'_, '_> {
    async fn get_identity_key_pair(&self) -> Result<IdentityKeyPair, SignalProtocolError> {
        self.shared
            .own(RecordKey::Identity(self.shared.identity), |content| {
                IdentityKeyPair::try_from(content).ok()
            })
    }

    async fn get_local_registration_id(&self) -> Result<u32, SignalProtocolError> {
        self.shared
            .own(RecordKey::RegistrationId(self.shared.identity), |content| {
                Some(u32::from_be_bytes(content.try_into().ok()?))
            })
    }

    async fn save_identity(
        &mut self,
        _address: &ProtocolAddress,
        _identity: &IdentityKey,
    ) -> Result<IdentityChange, SignalProtocolError> {
        Ok(IdentityChange::NewOrUnchanged)
    }

    async fn is_trusted_identity(
        &self,
        address: &ProtocolAddress,
        identity: &IdentityKey,
        _direction: Direction,
    ) -> Result<bool, SignalProtocolError> {
        Ok(*address == self.peer && *identity.serialize() == *self.trusted.bytes())
    }

    async fn get_identity(
        &self,
        address: &ProtocolAddress,
    ) -> Result<Option<IdentityKey>, SignalProtocolError> {
        if *address != self.peer {
            return Ok(None);
        }
        IdentityKey::decode(self.trusted.bytes()).map(Some)
    }
}

struct OneTimeKeys<'shared, 'records>(&'shared Shared<'records>);

#[async_trait(?Send)]
impl PreKeyStore for OneTimeKeys<'_, '_> {
    async fn get_pre_key(&self, id: PreKeyId) -> Result<PreKeyRecord, SignalProtocolError> {
        let content = self.0.one_of_ours(KeyKind::OneTime, id.into())?;
        let record = content.as_deref().and_then(one_time_record);
        PreKeyRecord::deserialize(record.ok_or(SignalProtocolError::InvalidPreKeyId)?)
    }

    async fn save_pre_key(
        &mut self,
        _id: PreKeyId,
        _record: &PreKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        Err(SignalProtocolError::InvalidState(
            "keys",
            "made by the upkeep only".to_owned(),
        ))
    }

    async fn remove_pre_key(&mut self, id: PreKeyId) -> Result<(), SignalProtocolError> {
        let key = RecordKey::Key(self.0.identity, KeyKind::OneTime, id.into());
        self.0.delete(key)
    }
}

struct SignedKeys<'shared, 'records>(&'shared Shared<'records>);

#[async_trait(?Send)]
impl SignedPreKeyStore for SignedKeys<'_, '_> {
    async fn get_signed_pre_key(
        &self,
        id: SignedPreKeyId,
    ) -> Result<SignedPreKeyRecord, SignalProtocolError> {
        let content = self.0.one_of_ours(KeyKind::Signed, id.into())?;
        SignedPreKeyRecord::deserialize(&content.ok_or(SignalProtocolError::InvalidSignedPreKeyId)?)
    }

    async fn save_signed_pre_key(
        &mut self,
        _id: SignedPreKeyId,
        _record: &SignedPreKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        Err(SignalProtocolError::InvalidState(
            "keys",
            "made by the upkeep only".to_owned(),
        ))
    }
}

struct PostQuantumKeys<'shared, 'records>(&'shared Shared<'records>);

impl PostQuantumKeys<'_, '_> {
    /// A last resort key is used again and again, but never twice by the same first message.
    fn use_last_resort(
        &self,
        number: u32,
        signed: u32,
        base_key: &PublicKey,
    ) -> Result<(), SignalProtocolError> {
        let key = RecordKey::SeenBaseKeys(self.0.identity, number);
        let mut seen = self.0.read(key)?.unwrap_or_default();
        let used = [signed.to_be_bytes().as_slice(), &base_key.serialize()].concat();
        let is_reused = seen.chunks(SEEN_BYTES).any(|entry| entry == used);
        if is_reused || seen.len() >= SEEN_BYTES * MAXIMUM_LAST_RESORT_USES {
            return Err(SignalProtocolError::InvalidMessage(
                CiphertextMessageType::PreKey,
                "the last resort key takes this message no more".to_owned(),
            ));
        }
        seen.extend(used);
        self.0.write(key, &seen)
    }
}

#[async_trait(?Send)]
impl KyberPreKeyStore for PostQuantumKeys<'_, '_> {
    async fn get_kyber_pre_key(
        &self,
        id: KyberPreKeyId,
    ) -> Result<KyberPreKeyRecord, SignalProtocolError> {
        let number = id.into();
        let content = match self.0.one_of_ours(KeyKind::OneTimePostQuantum, number)? {
            Some(content) => Some(content),
            None => self.0.one_of_ours(KeyKind::LastResort, number)?,
        };
        KyberPreKeyRecord::deserialize(&content.ok_or(SignalProtocolError::InvalidKyberPreKeyId)?)
    }

    async fn save_kyber_pre_key(
        &mut self,
        _id: KyberPreKeyId,
        _record: &KyberPreKeyRecord,
    ) -> Result<(), SignalProtocolError> {
        Err(SignalProtocolError::InvalidState(
            "keys",
            "made by the upkeep only".to_owned(),
        ))
    }

    async fn mark_kyber_pre_key_used(
        &mut self,
        kyber_prekey_id: KyberPreKeyId,
        ec_prekey_id: SignedPreKeyId,
        base_key: &PublicKey,
    ) -> Result<(), SignalProtocolError> {
        let number = kyber_prekey_id.into();
        if self
            .0
            .one_of_ours(KeyKind::OneTimePostQuantum, number)?
            .is_some()
        {
            let key = RecordKey::Key(self.0.identity, KeyKind::OneTimePostQuantum, number);
            return self.0.delete(key);
        }
        self.use_last_resort(number, ec_prekey_id.into(), base_key)
    }
}

fn parsed(kind: MessageKind, content: &[u8]) -> Result<CiphertextMessage, ProtocolFailure> {
    let message = match kind {
        MessageKind::FirstInSession => {
            PreKeySignalMessage::try_from(content).map(CiphertextMessage::PreKeySignalMessage)
        }
        MessageKind::InSession => {
            SignalMessage::try_from(content).map(CiphertextMessage::SignalMessage)
        }
        MessageKind::Unencrypted => return Err(ProtocolFailure::Malformed),
    };
    message.map_err(|_cause| ProtocolFailure::Malformed)
}

/// Reads a message from `peer`, using up the one-time keys it names.
///
/// # Errors
/// Fails when the message cannot be accepted or the records cannot be read or written.
pub fn decrypt(
    records: &mut dyn ProtocolRecords,
    us: Us,
    peer: Peer,
    kind: MessageKind,
    content: &[u8],
) -> Result<Vec<u8>, StepFailure> {
    let message = parsed(kind, content)?;
    let (from, ours) = (peer.address()?, us.address()?);
    let shared = Shared::new(records, us.identity);
    let outcome = at_once(message_decrypt(
        &message,
        &from,
        &ours,
        &mut Sessions(&shared, from.clone(), peer.device),
        &mut Identities {
            shared: &shared,
            peer: from.clone(),
            trusted: peer.identity,
        },
        &mut OneTimeKeys(&shared),
        &SignedKeys(&shared),
        &mut PostQuantumKeys(&shared),
        &mut random(),
    ));
    shared.finish(outcome)
}

/// Keeps the key with which `sender` writes to a group, which arrived in one of their sessions.
///
/// # Errors
/// Fails when it is no such key or the records cannot be read or written.
pub fn take_sender_key(
    records: &mut dyn ProtocolRecords,
    sender: PeerDevice,
    message: &[u8],
) -> Result<(), StepFailure> {
    let message = SenderKeyDistributionMessage::try_from(message)
        .map_err(|_cause| ProtocolFailure::Malformed)?;
    let from = address(&sender.account.to_string(), sender.device)?;
    let shared = Shared::new(records, OurIdentity::Account);
    let outcome = at_once(process_sender_key_distribution_message(
        &from,
        &message,
        &mut SenderKeys(&shared, from.clone(), sender),
    ));
    shared.finish(outcome)
}

/// Reads a message `sender` wrote to a group.
///
/// # Errors
/// Fails when there is no key for it, it cannot be accepted or the records cannot be read or
/// written.
pub fn decrypt_group(
    records: &mut dyn ProtocolRecords,
    sender: PeerDevice,
    content: &[u8],
) -> Result<Vec<u8>, StepFailure> {
    let from = address(&sender.account.to_string(), sender.device)?;
    let shared = Shared::new(records, OurIdentity::Account);
    let outcome = at_once(group_decrypt(
        content,
        &mut SenderKeys(&shared, from.clone(), sender),
        &from,
    ));
    shared.finish(outcome)
}

/// Encrypts `plaintext` for `peer` in the current session.
///
/// # Errors
/// Fails when there is no usable session or the records cannot be read or written.
pub fn encrypt(
    records: &mut dyn ProtocolRecords,
    us: Us,
    peer: Peer,
    plaintext: &[u8],
    now: SystemTime,
) -> Result<Encrypted, StepFailure> {
    let (to, ours) = (peer.address()?, us.address()?);
    let shared = Shared::new(records, us.identity);
    let outcome = at_once(message_encrypt(
        plaintext,
        &to,
        &ours,
        &mut Sessions(&shared, to.clone(), peer.device),
        &mut Identities {
            shared: &shared,
            peer: to.clone(),
            trusted: peer.identity,
        },
        now,
        &mut random(),
    ));
    let message = shared.finish(outcome)?;
    let kind = match message {
        CiphertextMessage::PreKeySignalMessage(_) => MessageKind::FirstInSession,
        _ => MessageKind::InSession,
    };
    Ok(Encrypted {
        kind,
        content: message.serialize().to_vec(),
    })
}

fn bundle_of(bundle: &DeviceBundle) -> Result<PreKeyBundle, SignalProtocolError> {
    let one_time = match &bundle.one_time {
        Some(key) => Some((
            PreKeyId::from(key.number),
            PublicKey::deserialize(&key.public_key)?,
        )),
        None => None,
    };
    let device = SignalDeviceId::new(bundle.device.number())
        .map_err(|_cause| SignalProtocolError::InvalidArgument("device".to_owned()))?;
    PreKeyBundle::new(
        bundle.registration_id,
        device,
        one_time,
        SignedPreKeyId::from(bundle.signed.number),
        PublicKey::deserialize(&bundle.signed.public_key)?,
        bundle.signed.signature.clone(),
        KyberPreKeyId::from(bundle.post_quantum.number),
        kem::PublicKey::deserialize(&bundle.post_quantum.public_key)?,
        bundle.post_quantum.signature.clone(),
        IdentityKey::decode(bundle.identity.bytes())?,
    )
}

/// Starts a session with `peer` from what Signal handed out for that device.
///
/// # Errors
/// Fails when the bundle is not the trusted identity's or the records cannot be written.
pub fn start_session(
    records: &mut dyn ProtocolRecords,
    us: Us,
    peer: Peer,
    bundle: &DeviceBundle,
    now: SystemTime,
) -> Result<(), StepFailure> {
    let bundle = bundle_of(bundle).map_err(|_cause| ProtocolFailure::Malformed)?;
    let (to, ours) = (peer.address()?, us.address()?);
    let shared = Shared::new(records, us.identity);
    let outcome = at_once(process_prekey_bundle(
        &to,
        &ours,
        &mut Sessions(&shared, to.clone(), peer.device),
        &mut Identities {
            shared: &shared,
            peer: to.clone(),
            trusted: peer.identity,
        },
        &bundle,
        now,
        &mut random(),
    ));
    shared.finish(outcome)
}

/// The registration of `device` that its current session was made with, when there is a session
/// that can be written in.
///
/// # Errors
/// Fails when the records cannot be read, or as repairable when the saved session is damaged.
pub fn remote_registration_id(
    records: &mut dyn ProtocolRecords,
    identity: OurIdentity,
    device: PeerDevice,
) -> Result<Option<u32>, StepFailure> {
    let Some(content) = records.record(RecordKey::Session(identity, device))? else {
        return Ok(None);
    };
    let session =
        SessionRecord::deserialize(&content).map_err(|_cause| ProtocolFailure::Repairable)?;
    // A session that was set aside names no registration.
    Ok(session.remote_registration_id().ok())
}

/// Why nothing could be written to the devices of an account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unwritten {
    /// There is no session with any of them.
    NoSession,
    /// The session with this one cannot be written in.
    Unusable(DeviceId),
    /// Our records could not be read or written.
    Records,
}

impl From<RecordsFailure> for Unwritten {
    fn from(_failure: RecordsFailure) -> Self {
        Self::Records
    }
}

fn write_to_device(
    records: &mut dyn ProtocolRecords,
    us: Us,
    peer: Peer,
    plaintext: &[u8],
    now: SystemTime,
) -> Result<DeviceMessage, Unwritten> {
    let device = peer.device.device;
    let failed = |failure| match failure {
        StepFailure::Records(_) => Unwritten::Records,
        StepFailure::Protocol(_) => Unwritten::Unusable(device),
    };
    // A session that was set aside stays, for what was sent in it, and a new one is needed.
    let registration_id = remote_registration_id(records, us.identity, peer.device)
        .map_err(failed)?
        .ok_or(Unwritten::NoSession)?;
    let encrypted = encrypt(records, us, peer, plaintext, now).map_err(failed)?;
    Ok(DeviceMessage {
        device,
        registration_id,
        kind: encrypted.kind,
        content: encrypted.content,
    })
}

/// `plaintext` written in the session with every device of `account`, which holds `identity`, to
/// all of them or to none.
///
/// # Errors
/// Fails when there is no session, one of them cannot be written in, or the records fail.
pub fn write_to_devices(
    records: &mut dyn ProtocolRecords,
    us: Us,
    account: AccountId,
    identity: Identity,
    plaintext: &[u8],
    now: SystemTime,
) -> Result<Vec<DeviceMessage>, Unwritten> {
    let mut devices = records.session_devices(us.identity, account)?;
    // A device does not write to itself.
    devices.retain(|&device| (account, device) != (us.account, us.device));
    if devices.is_empty() {
        return Err(Unwritten::NoSession);
    }
    devices
        .into_iter()
        .map(|device| {
            let device = PeerDevice { account, device };
            write_to_device(records, us, Peer { device, identity }, plaintext, now)
        })
        .collect()
}

/// Sets the current session with `device` aside, if there is one. What was sent in it can still be
/// read, and the next message to the device starts a new one.
///
/// # Errors
/// Fails when the records cannot be read or written. A damaged session is left as it is.
pub fn set_aside(
    records: &mut dyn ProtocolRecords,
    identity: OurIdentity,
    device: PeerDevice,
) -> Result<(), RecordsFailure> {
    let key = RecordKey::Session(identity, device);
    let Some(content) = records.record(key)? else {
        return Ok(());
    };
    let Ok(mut session) = SessionRecord::deserialize(&content) else {
        return Ok(());
    };
    if session.archive_current_state().is_err() {
        return Ok(());
    }
    let archived = session.serialize().map_err(|_cause| RecordsFailure)?;
    records.save(key, &archived)
}

/// Whether the current session got no answer for so long that nothing more can be written in it.
fn has_expired(session: &SessionRecord, now: SystemTime) -> bool {
    let is_usable = |requirements| {
        session
            .has_usable_sender_chain(now, requirements)
            .unwrap_or(false)
    };
    is_usable(SessionUsabilityRequirements::empty())
        && !is_usable(SessionUsabilityRequirements::NotStale)
}

/// Sets aside each current session with `account` that has expired, so that a new one is started
/// before it is needed. Returns whether there was one.
///
/// # Errors
/// Fails when the records cannot be read or written.
pub fn set_aside_expired(
    records: &mut dyn ProtocolRecords,
    identity: OurIdentity,
    account: AccountId,
    now: SystemTime,
) -> Result<bool, RecordsFailure> {
    let mut is_any_set_aside = false;
    for device in records.session_devices(identity, account)? {
        let device = PeerDevice { account, device };
        let content = records.record(RecordKey::Session(identity, device))?;
        let session = content.and_then(|content| SessionRecord::deserialize(&content).ok());
        if session.is_some_and(|session| has_expired(&session, now)) {
            set_aside(records, identity, device)?;
            is_any_set_aside = true;
        }
    }
    Ok(is_any_set_aside)
}

/// Sets the current session with `device` aside when it is the one `ratchet_key` names, so that
/// the next message starts anew. Returns whether it did.
///
/// # Errors
/// Fails when the records cannot be read or written, or the saved session is damaged.
pub fn archive_if_current(
    records: &mut dyn ProtocolRecords,
    identity: OurIdentity,
    device: PeerDevice,
    ratchet_key: &[u8],
) -> Result<bool, StepFailure> {
    let Ok(ratchet_key) = PublicKey::deserialize(ratchet_key) else {
        return Ok(false);
    };
    let key = RecordKey::Session(identity, device);
    let Some(content) = records.record(key)? else {
        return Ok(false);
    };
    let damaged = |_cause: SignalProtocolError| StepFailure::Records(RecordsFailure);
    let mut session = SessionRecord::deserialize(&content).map_err(damaged)?;
    if !session
        .current_ratchet_key_matches(&ratchet_key)
        .map_err(damaged)?
    {
        return Ok(false);
    }
    session.archive_current_state().map_err(damaged)?;
    records.save(key, &session.serialize().map_err(damaged)?)?;
    Ok(true)
}

/// What to send back, unencrypted, to the device whose message could not be read.
#[must_use]
pub fn retry_request(
    content: &[u8],
    form: Form,
    sent_milliseconds: u64,
    sender: DeviceId,
) -> Option<Vec<u8>> {
    let kind = match form {
        Form::Session(MessageKind::FirstInSession) => CiphertextMessageType::PreKey,
        Form::Session(MessageKind::InSession) => CiphertextMessageType::Whisper,
        Form::Group => CiphertextMessageType::SenderKey,
        Form::Session(MessageKind::Unencrypted) | Form::Plaintext => return None,
    };
    let sent = Timestamp::from_epoch_millis(sent_milliseconds);
    let error =
        DecryptionErrorMessage::for_original(content, kind, sent, sender.number().into()).ok()?;
    Some(PlaintextContent::from(error).serialized().to_vec())
}

/// Reads an unencrypted message, which is taken only when it asks to send again.
#[must_use]
pub fn read_retry_request(content: &[u8]) -> Option<RetryRequest> {
    let plaintext = PlaintextContent::try_from(content).ok()?;
    let error = extract_decryption_error_message_from_serialized_content(plaintext.body()).ok()?;
    Some(RetryRequest {
        device: u8::try_from(error.device_id()).ok().and_then(DeviceId::new),
        ratchet_key: error.ratchet_key().map(|key| key.serialize().to_vec()),
    })
}
