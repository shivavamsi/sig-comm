//! The daemon's side of a conversation, against a contact that uses libsignal's own stores.

mod memory_records;

use std::time::{Duration, SystemTime};

use libsignal_protocol::{
    CiphertextMessage, DeviceId as SignalDeviceId, GenericSignedPreKey, IdentityKey,
    IdentityKeyPair, InMemSenderKeyStore, InMemSignalProtocolStore, KeyPair, KyberPreKeyId,
    KyberPreKeyRecord, KyberPreKeyStore, PlaintextContent, PreKeyBundle, PreKeyId, PreKeyRecord,
    PreKeySignalMessage, PreKeyStore, ProtocolAddress, PublicKey, SenderKeyStore, SessionStore,
    SignalMessage, SignedPreKeyId, SignedPreKeyRecord, SignedPreKeyStore, Timestamp,
    create_sender_key_distribution_message,
    extract_decryption_error_message_from_serialized_content, group_decrypt, group_encrypt, kem,
    message_decrypt, message_encrypt, process_prekey_bundle,
    process_sender_key_distribution_message,
};
use memory_records::MemoryRecords;
use rand::TryRngCore as _;
use sig_comm_core::account::DeviceId;
use sig_comm_core::key_supply::{
    DeviceBundle, KeyUpload, Needs, PublicPreKey, SignedPublicKey, UpkeepProgress,
};
use sig_comm_core::limits::MAXIMUM_LAST_RESORT_USES;
use sig_comm_core::limits::MAXIMUM_SESSION_RECORD_BYTES;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_error::{ProtocolFailure, StepFailure};
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, PeerDevice, ProtocolRecords, RecordKey,
};
use sig_comm_core::trust::Identity;
use sig_comm_signal::envelope::Form;
use sig_comm_signal::key_upload;
use sig_comm_signal::sessions::{
    self, MessageKind, Peer, Unwritten, Us, read_retry_request, retry_request,
};

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const OUR_REGISTRATION_ID: u32 = 77;
const THEIR_REGISTRATION_ID: u32 = 88;

fn random() -> impl rand::Rng + rand::CryptoRng {
    rand::rngs::OsRng.unwrap_err()
}

fn at_once<Outcome>(step: impl Future<Output = Outcome>) -> Outcome {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("a runtime");
    runtime.block_on(step)
}

fn device(number: u8) -> DeviceId {
    DeviceId::new(number).expect("a device")
}

fn identity_of(key: &IdentityKey) -> Identity {
    Identity::from_bytes(&key.serialize()).expect("an identity")
}

fn address(account: AccountId, number: u8) -> ProtocolAddress {
    let number = SignalDeviceId::new(number).expect("a device");
    ProtocolAddress::new(account.to_string(), number)
}

/// The daemon: its records and the keys it has uploaded.
struct Daemon {
    us: Us,
    records: MemoryRecords,
    identity: Identity,
    progress: UpkeepProgress,
}

const US: Us = Us {
    identity: OurIdentity::Account,
    account: OURS,
    device: DeviceId::new(2).expect("a device"),
};

/// The address others write to, which Signal marks when it is the phone number's.
fn our_address(identity: OurIdentity) -> ProtocolAddress {
    let number = SignalDeviceId::new(US.device.number()).expect("a device");
    let name = match identity {
        OurIdentity::Account => OURS.to_string(),
        OurIdentity::Phone => format!("PNI:{OURS}"),
    };
    ProtocolAddress::new(name, number)
}

impl Daemon {
    fn new() -> Self {
        Self::known_by(OurIdentity::Account)
    }

    fn known_by(identity: OurIdentity) -> Self {
        let keys = IdentityKeyPair::generate(&mut random());
        let mut records = MemoryRecords::default();
        records
            .save(RecordKey::Identity(identity), &keys.serialize())
            .expect("saved");
        records
            .save(
                RecordKey::RegistrationId(identity),
                &OUR_REGISTRATION_ID.to_be_bytes(),
            )
            .expect("saved");
        Self {
            us: Us { identity, ..US },
            records,
            identity: identity_of(keys.identity_key()),
            progress: UpkeepProgress::linked_at(SystemTime::now()),
        }
    }

    /// Makes and saves keys of every kind, and gives what would be uploaded.
    fn supply(&mut self) -> KeyUpload {
        let needs = Needs {
            one_time: true,
            one_time_post_quantum: true,
            signed: true,
        };
        let made = key_upload::generate(
            &self.records,
            self.us.identity,
            needs,
            &mut self.progress,
            SystemTime::now(),
        )
        .expect("generated");
        for (key, content) in &made.records {
            self.records.save(*key, content).expect("saved");
        }
        made.upload
    }

    fn decrypt(&mut self, contact: &Contact, message: &Sent) -> Result<Vec<u8>, StepFailure> {
        sessions::decrypt(
            &mut self.records,
            self.us,
            contact.peer(),
            message.0,
            &message.1,
        )
    }

    fn encrypt(&mut self, contact: &Contact, text: &str) -> Result<Sent, StepFailure> {
        let encrypted = sessions::encrypt(
            &mut self.records,
            self.us,
            contact.peer(),
            text.as_bytes(),
            SystemTime::now(),
        )?;
        Ok((encrypted.kind, encrypted.content))
    }
}

type Sent = (MessageKind, Vec<u8>);

fn ciphertext((kind, content): &Sent) -> CiphertextMessage {
    match kind {
        MessageKind::FirstInSession => CiphertextMessage::PreKeySignalMessage(
            PreKeySignalMessage::try_from(content.as_slice()).expect("a first message"),
        ),
        MessageKind::InSession | MessageKind::Unencrypted => CiphertextMessage::SignalMessage(
            SignalMessage::try_from(content.as_slice()).expect("a message"),
        ),
    }
}

fn kind_and_content(message: &CiphertextMessage) -> Sent {
    let kind = match message {
        CiphertextMessage::PreKeySignalMessage(_) => MessageKind::FirstInSession,
        _ => MessageKind::InSession,
    };
    (kind, message.serialize().to_vec())
}

/// A contact's phone, running Signal's library.
struct Contact {
    store: InMemSignalProtocolStore,
    identity: Identity,
    /// Which of the daemon's addresses this contact writes to.
    writes_to: ProtocolAddress,
}

impl Contact {
    fn new() -> Self {
        let keys = IdentityKeyPair::generate(&mut random());
        Self {
            identity: identity_of(keys.identity_key()),
            store: InMemSignalProtocolStore::new(keys, THEIR_REGISTRATION_ID).expect("a store"),
            writes_to: our_address(OurIdentity::Account),
        }
    }

    fn peer(&self) -> Peer {
        Peer {
            device: PeerDevice {
                account: ALEX,
                device: device(1),
            },
            identity: self.identity,
        }
    }

    /// Starts a session from what the daemon uploaded. Without one-time keys, Signal has none left.
    fn start(&mut self, daemon: &Daemon, upload: &KeyUpload, with_one_time_keys: bool) {
        let public = |bytes: &[u8]| PublicKey::deserialize(bytes).expect("a key");
        let signed = upload.signed.clone().expect("a signed key");
        let post_quantum = if with_one_time_keys {
            upload.one_time_post_quantum[0].clone()
        } else {
            upload.last_resort.clone().expect("a last resort")
        };
        let one_time = with_one_time_keys.then(|| {
            let key = &upload.one_time[0];
            (PreKeyId::from(key.number), public(&key.public_key))
        });
        let bundle = PreKeyBundle::new(
            OUR_REGISTRATION_ID,
            SignalDeviceId::new(2).expect("a device"),
            one_time,
            SignedPreKeyId::from(signed.number),
            public(&signed.public_key),
            signed.signature,
            KyberPreKeyId::from(post_quantum.number),
            kem::PublicKey::deserialize(&post_quantum.public_key).expect("a key"),
            post_quantum.signature,
            IdentityKey::decode(daemon.identity.bytes()).expect("a key"),
        )
        .expect("a bundle");
        self.writes_to = our_address(daemon.us.identity);
        at_once(process_prekey_bundle(
            &self.writes_to,
            &address(ALEX, 1),
            &mut self.store.session_store,
            &mut self.store.identity_store,
            &bundle,
            SystemTime::now(),
            &mut random(),
        ))
        .expect("a session");
    }

    fn write(&mut self, text: &str) -> Sent {
        let message = at_once(message_encrypt(
            text.as_bytes(),
            &self.writes_to,
            &address(ALEX, 1),
            &mut self.store.session_store,
            &mut self.store.identity_store,
            SystemTime::now(),
            &mut random(),
        ))
        .expect("encrypted");
        kind_and_content(&message)
    }

    fn read(&mut self, message: &Sent) -> Result<Vec<u8>, libsignal_protocol::SignalProtocolError> {
        at_once(message_decrypt(
            &ciphertext(message),
            &self.writes_to,
            &address(ALEX, 1),
            &mut self.store.session_store,
            &mut self.store.identity_store,
            &mut self.store.pre_key_store,
            &self.store.signed_pre_key_store,
            &mut self.store.kyber_pre_key_store,
            &mut random(),
        ))
    }

    /// Makes keys as a phone does and gives the bundle Signal would hand out.
    fn bundle(&mut self) -> DeviceBundle {
        let keys = at_once(libsignal_protocol::IdentityKeyStore::get_identity_key_pair(
            &self.store.identity_store,
        ))
        .expect("our keys");
        let one_time = KeyPair::generate(&mut random());
        let signed = KeyPair::generate(&mut random());
        let sign = |key: &[u8]| {
            keys.private_key()
                .calculate_signature(key, &mut random())
                .expect("signed")
                .to_vec()
        };
        let signature = sign(&signed.public_key.serialize());
        let post_quantum = KyberPreKeyRecord::generate(
            kem::KeyType::Kyber1024,
            KyberPreKeyId::from(5),
            keys.private_key(),
        )
        .expect("a key");
        let now = Timestamp::from_epoch_millis(1);
        at_once(self.store.pre_key_store.save_pre_key(
            PreKeyId::from(3),
            &PreKeyRecord::new(PreKeyId::from(3), &one_time),
        ))
        .expect("saved");
        at_once(self.store.signed_pre_key_store.save_signed_pre_key(
            SignedPreKeyId::from(4),
            &SignedPreKeyRecord::new(SignedPreKeyId::from(4), now, &signed, &signature),
        ))
        .expect("saved");
        at_once(
            self.store
                .kyber_pre_key_store
                .save_kyber_pre_key(KyberPreKeyId::from(5), &post_quantum),
        )
        .expect("saved");
        DeviceBundle {
            device: device(1),
            registration_id: THEIR_REGISTRATION_ID,
            identity: self.identity,
            signed: SignedPublicKey {
                number: 4,
                public_key: signed.public_key.serialize().to_vec(),
                signature,
            },
            one_time: Some(PublicPreKey {
                number: 3,
                public_key: one_time.public_key.serialize().to_vec(),
            }),
            post_quantum: SignedPublicKey {
                number: 5,
                public_key: post_quantum
                    .public_key()
                    .expect("a key")
                    .serialize()
                    .to_vec(),
                signature: post_quantum.signature().expect("a signature"),
            },
        }
    }
}

/// A daemon and a contact who has written once from the uploaded keys.
fn talking() -> (Daemon, Contact, Sent) {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let upload = daemon.supply();
    contact.start(&daemon, &upload, true);
    let first = contact.write("hello");
    assert_eq!(daemon.decrypt(&contact, &first), Ok(b"hello".to_vec()));
    (daemon, contact, first)
}

fn failed(failure: ProtocolFailure) -> Result<Vec<u8>, StepFailure> {
    Err(StepFailure::Protocol(failure))
}

/// Changes one byte of the authentication code, so the message still parses.
fn damaged((kind, content): &Sent) -> Sent {
    let mut content = content.clone();
    let end = match kind {
        MessageKind::InSession | MessageKind::Unencrypted => content.len(),
        // Fields of the first message follow the message within it.
        MessageKind::FirstInSession => {
            let first = PreKeySignalMessage::try_from(content.as_slice()).expect("a first message");
            let within = first.message().serialized();
            let start = content
                .windows(within.len())
                .position(|window| window == within)
                .expect("within");
            start + within.len()
        }
    };
    content[end - 1] ^= 1;
    (*kind, content)
}

#[test]
fn reads_what_a_contact_who_used_our_uploaded_keys_writes_and_answers() {
    let (mut daemon, mut contact, _first) = talking();

    let answer = daemon.encrypt(&contact, "hi").expect("encrypted");

    assert_eq!(answer.0, MessageKind::InSession);
    assert_eq!(contact.read(&answer).expect("read"), b"hi");
    let more = contact.write("how are you");
    assert_eq!(more.0, MessageKind::InSession);
    assert_eq!(daemon.decrypt(&contact, &more), Ok(b"how are you".to_vec()));
}

#[test]
fn uses_a_one_time_key_of_each_kind_once() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let upload = daemon.supply();
    let used = |daemon: &Daemon| {
        let one_time = RecordKey::Key(
            OurIdentity::Account,
            KeyKind::OneTime,
            upload.one_time[0].number,
        );
        let post_quantum = RecordKey::Key(
            OurIdentity::Account,
            KeyKind::OneTimePostQuantum,
            upload.one_time_post_quantum[0].number,
        );
        [one_time, post_quantum].map(|key| daemon.records.record(key).expect("read").is_none())
    };
    assert_eq!(used(&daemon), [false, false]);
    contact.start(&daemon, &upload, true);

    let first = contact.write("hello");
    daemon.decrypt(&contact, &first).expect("read");

    assert_eq!(used(&daemon), [true, true]);
}

#[test]
fn starts_a_session_with_a_contacts_bundle() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let bundle = contact.bundle();

    sessions::start_session(
        &mut daemon.records,
        US,
        contact.peer(),
        &bundle,
        SystemTime::now(),
    )
    .expect("a session");
    let first = daemon.encrypt(&contact, "hello").expect("encrypted");

    assert_eq!(first.0, MessageKind::FirstInSession);
    assert_eq!(contact.read(&first).expect("read"), b"hello");
}

#[test]
fn tells_a_repeated_message_from_a_damaged_one() {
    let (mut daemon, mut contact, first) = talking();
    let next = contact.write("next");
    let damaged = damaged(&next);

    assert_eq!(
        daemon.decrypt(&contact, &damaged),
        failed(ProtocolFailure::Repairable)
    );
    assert_eq!(daemon.decrypt(&contact, &next), Ok(b"next".to_vec()));
    assert_eq!(
        daemon.decrypt(&contact, &next),
        failed(ProtocolFailure::Duplicate)
    );
    assert_eq!(
        daemon.decrypt(&contact, &first),
        failed(ProtocolFailure::Duplicate)
    );
}

#[test]
fn refuses_an_identity_that_is_not_the_trusted_one() {
    let (mut daemon, _contact, _first) = talking();
    let mut impostor = Contact::new();
    let upload = daemon.supply();
    impostor.start(&daemon, &upload, true);
    let message = impostor.write("it is me");
    let trusted = Contact::new().peer();

    let read = sessions::decrypt(&mut daemon.records, US, trusted, message.0, &message.1);

    assert_eq!(read, failed(ProtocolFailure::ChangedIdentity));
    let bundle = impostor.bundle();
    assert_eq!(
        sessions::start_session(&mut daemon.records, US, trusted, &bundle, SystemTime::now()),
        Err(StepFailure::Protocol(ProtocolFailure::ChangedIdentity))
    );
}

#[test]
fn calls_what_is_no_message_malformed() {
    let (mut daemon, contact, _first) = talking();

    for kind in [MessageKind::FirstInSession, MessageKind::InSession] {
        for content in [Vec::new(), vec![0xff; 4], vec![0x44; 200]] {
            let read = daemon.decrypt(&contact, &(kind, content));
            assert_eq!(read, failed(ProtocolFailure::Malformed), "{kind:?}");
        }
    }
}

#[test]
fn calls_a_message_without_a_session_repairable() {
    let (_daemon, mut contact, _first) = talking();
    let next = contact.write("next");
    let mut forgetful = Daemon::new();

    assert_eq!(
        forgetful.decrypt(&contact, &next),
        failed(ProtocolFailure::Repairable)
    );
    assert_eq!(
        forgetful.encrypt(&contact, "hello").map(|_| ()),
        Err(StepFailure::Protocol(ProtocolFailure::Repairable))
    );
}

#[test]
fn does_not_let_one_first_message_start_two_sessions_from_the_last_resort_key() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let upload = daemon.supply();
    contact.start(&daemon, &upload, false);
    let first = contact.write("hello");
    daemon.decrypt(&contact, &first).expect("read");
    let session = RecordKey::Session(OurIdentity::Account, contact.peer().device);
    daemon.records.remove(session).expect("removed");

    let again = daemon.decrypt(&contact, &first);

    assert_eq!(again, failed(ProtocolFailure::Repairable));
    assert_eq!(daemon.records.record(session), Ok(None));
}

#[test]
fn takes_no_more_first_messages_on_a_last_resort_key_than_its_limit() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let upload = daemon.supply();
    let last_resort = upload.last_resort.as_ref().expect("a last resort").number;
    // One entry of 37 bytes for each first message seen, one short of the limit.
    let seen = RecordKey::SeenBaseKeys(OurIdentity::Account, last_resort);
    let almost_full = vec![0; 37 * (MAXIMUM_LAST_RESORT_USES - 1)];
    daemon.records.save(seen, &almost_full).expect("saved");

    contact.start(&daemon, &upload, false);
    let last_taken = contact.write("the last one");
    assert_eq!(
        daemon.decrypt(&contact, &last_taken),
        Ok(b"the last one".to_vec())
    );
    let mut another = Contact::new();
    let session = RecordKey::Session(OurIdentity::Account, contact.peer().device);
    daemon.records.remove(session).expect("removed");
    another.start(&daemon, &upload, false);
    let one_too_many = another.write("one too many");

    assert_eq!(
        daemon.decrypt(&another, &one_too_many),
        failed(ProtocolFailure::Repairable)
    );
}

#[test]
fn reads_what_a_contact_sends_to_the_phone_numbers_identity() {
    let mut daemon = Daemon::known_by(OurIdentity::Phone);
    let mut contact = Contact::new();
    let upload = daemon.supply();
    contact.start(&daemon, &upload, true);
    let first = contact.write("hello");

    assert_eq!(daemon.decrypt(&contact, &first), Ok(b"hello".to_vec()));
    let answer = daemon.encrypt(&contact, "hi").expect("encrypted");
    assert_eq!(contact.read(&answer).expect("read"), b"hi");
}

#[test]
fn keeps_the_current_session_and_the_three_before_it() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    for _ in 0..6 {
        let upload = daemon.supply();
        contact.start(&daemon, &upload, true);
        let first = contact.write("again");
        daemon.decrypt(&contact, &first).expect("read");
    }

    let session = RecordKey::Session(OurIdentity::Account, contact.peer().device);
    let saved = daemon
        .records
        .record(session)
        .expect("read")
        .expect("saved");
    let record = libsignal_protocol::SessionRecord::deserialize(&saved).expect("a session");

    assert_eq!(record.archived_session_count(), 3);
}

#[test]
fn blames_its_own_storage_and_not_the_message() {
    let (mut daemon, mut contact, _first) = talking();
    let next = contact.write("next");
    daemon.records.fails_to_save = true;

    let read = daemon.decrypt(&contact, &next);

    assert_eq!(
        read,
        Err(StepFailure::Records(
            sig_comm_core::protocol_records::RecordsFailure
        ))
    );
}

#[test]
fn asks_the_sender_to_send_again_with_what_their_app_needs() {
    let (_daemon, mut contact, _first) = talking();
    let unread = contact.write("lost");

    let request = retry_request(
        &unread.1,
        Form::Session(unread.0),
        1_700_000_000_000,
        device(1),
    )
    .expect("a request");

    let content = PlaintextContent::try_from(request.as_slice()).expect("plaintext");
    let error = extract_decryption_error_message_from_serialized_content(content.body())
        .expect("a decryption error");
    assert_eq!(error.device_id(), 1);
    assert_eq!(error.timestamp().epoch_millis(), 1_700_000_000_000);
    let session = at_once(contact.store.session_store.load_session(&address(OURS, 2)))
        .expect("read")
        .expect("a session");
    let ratchet = error.ratchet_key().expect("a ratchet key");
    assert!(
        session
            .current_ratchet_key_matches(ratchet)
            .expect("compared")
    );
}

#[test]
fn starts_anew_when_the_contact_could_not_read_what_the_current_session_wrote() {
    let (mut daemon, mut contact, _first) = talking();
    let unread = daemon.encrypt(&contact, "lost").expect("encrypted");
    let request =
        retry_request(&unread.1, Form::Session(unread.0), 1, US.device).expect("a request");
    let asked = read_retry_request(&request).expect("a request");
    assert_eq!(asked.device, Some(US.device));
    let ratchet = asked.ratchet_key.expect("a ratchet key");
    let device = contact.peer().device;
    let archive = |daemon: &mut Daemon, ratchet: &[u8]| {
        sessions::archive_if_current(&mut daemon.records, US.identity, device, ratchet)
    };

    let another = KeyPair::generate(&mut random()).public_key.serialize();
    assert_eq!(archive(&mut daemon, &another), Ok(false));
    assert_eq!(archive(&mut daemon, &ratchet), Ok(true));
    assert_eq!(archive(&mut daemon, &ratchet), Ok(false), "only once");

    assert_eq!(
        daemon.encrypt(&contact, "again").map(|_| ()),
        Err(StepFailure::Protocol(ProtocolFailure::Repairable))
    );
    let bundle = contact.bundle();
    sessions::start_session(
        &mut daemon.records,
        US,
        contact.peer(),
        &bundle,
        SystemTime::now(),
    )
    .expect("a new session");
    let again = daemon.encrypt(&contact, "again").expect("encrypted");
    assert_eq!(contact.read(&again).expect("read"), b"again");
}

#[test]
fn writes_anew_after_setting_a_session_aside_and_still_reads_what_was_sent_in_it() {
    let (mut daemon, mut contact, _first) = talking();
    let late = contact.write("late");
    let device = contact.peer().device;
    let identity = contact.identity;
    let write = |daemon: &mut Daemon| {
        let records = &mut daemon.records;
        sessions::write_to_devices(records, US, ALEX, identity, b"x", SystemTime::now())
    };

    sessions::set_aside(&mut daemon.records, US.identity, device).expect("set aside");

    // There is a session to start, not a broken one to remove.
    assert_eq!(write(&mut daemon), Err(Unwritten::NoSession));
    let bundle = contact.bundle();
    let peer = contact.peer();
    sessions::start_session(&mut daemon.records, US, peer, &bundle, SystemTime::now())
        .expect("a new session");
    let written = write(&mut daemon).expect("written");
    assert_eq!(written[0].kind, MessageKind::FirstInSession);
    assert_eq!(daemon.decrypt(&contact, &late), Ok(b"late".to_vec()));
}

#[test]
fn sets_nothing_aside_without_a_session() {
    let mut daemon = Daemon::new();
    let device = Contact::new().peer().device;

    let outcome = sessions::set_aside(&mut daemon.records, US.identity, device);

    assert_eq!(outcome, Ok(()));
    let key = RecordKey::Session(US.identity, device);
    assert_eq!(daemon.records.record(key), Ok(None));
}

const A_DAY: Duration = Duration::from_hours(24);

#[test]
fn sets_aside_a_session_that_got_no_answer_for_30_days() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let bundle = contact.bundle();
    let peer = contact.peer();
    let started = SystemTime::now();
    sessions::start_session(&mut daemon.records, US, peer, &bundle, started).expect("a session");
    let expire = |daemon: &mut Daemon, days| {
        let at = started + A_DAY * days;
        sessions::set_aside_expired(&mut daemon.records, US.identity, ALEX, at)
    };

    assert_eq!(expire(&mut daemon, 29), Ok(false));
    assert_eq!(expire(&mut daemon, 31), Ok(true));
    assert_eq!(expire(&mut daemon, 31), Ok(false), "only once");

    let written = sessions::write_to_devices(
        &mut daemon.records,
        US,
        ALEX,
        contact.identity,
        b"x",
        SystemTime::now(),
    );
    assert_eq!(written, Err(Unwritten::NoSession));
}

#[test]
fn keeps_a_session_that_was_answered_however_old() {
    let (mut daemon, _contact, _first) = talking();
    let at = SystemTime::now() + A_DAY * 365;

    let expired = sessions::set_aside_expired(&mut daemon.records, US.identity, ALEX, at);

    assert_eq!(expired, Ok(false));
}

#[test]
fn keeps_a_session_no_larger_than_its_limit_and_still_reads_what_outgrew_it() {
    let (mut daemon, mut contact, _first) = talking();
    let key = RecordKey::Session(daemon.us.identity, contact.peer().device);
    let size = |daemon: &Daemon| {
        let record = daemon.records.record(key).expect("read");
        record.map(|content| content.len())
    };
    let mut reads_after_losing_2_000 = |daemon: &mut Daemon| {
        let last = (0..2_001).map(|_| contact.write("lost")).last();
        let outcome = daemon.decrypt(&contact, &last.expect("written"));
        assert!(outcome.is_ok(), "{:?}", outcome.map(|_| ()));
        let answer = daemon.encrypt(&contact, "on we go");
        answer.map(|answer| contact.read(&answer).expect("read"))
    };

    assert!(reads_after_losing_2_000(&mut daemon).is_ok());
    let held = size(&daemon).expect("a session");
    assert!(held <= MAXIMUM_SESSION_RECORD_BYTES, "{held}");

    assert!(reads_after_losing_2_000(&mut daemon).is_err(), "no session");
    assert_eq!(size(&daemon), None);
}

#[test]
fn takes_only_a_retry_request_from_a_plaintext_message() {
    for content in [Vec::new(), vec![0xc0], vec![0xc0, 0x80], b"hello".to_vec()] {
        assert!(read_retry_request(&content).is_none(), "{content:?}");
    }
}

fn report(line: &str) {
    use std::io::Write as _;
    std::io::stdout()
        .write_all(format!("{line}\n").as_bytes())
        .expect("reported");
}

fn session_bytes(daemon: &Daemon, contact: &Contact) -> usize {
    let key = RecordKey::Session(daemon.us.identity, contact.peer().device);
    let record = daemon.records.record(key).expect("read");
    record.expect("a session").len()
}

/// Run by name in a release build, for the M1 evidence: `--ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measures_record_sizes_and_protocol_time() {
    let (mut daemon, mut contact, _first) = talking();
    report(&format!(
        "after one message: {}",
        session_bytes(&daemon, &contact)
    ));

    let mut reading = Vec::new();
    let mut writing = Vec::new();
    for _ in 0..1_000 {
        let started = std::time::Instant::now();
        let answer = daemon
            .encrypt(&contact, &"x".repeat(160))
            .expect("encrypted");
        writing.push(started.elapsed());
        contact.read(&answer).expect("read");
        let message = contact.write(&"y".repeat(160));
        let started = std::time::Instant::now();
        daemon.decrypt(&contact, &message).expect("read");
        reading.push(started.elapsed());
    }
    report(&format!(
        "after 1,000 exchanges: {}",
        session_bytes(&daemon, &contact)
    ));
    for (name, mut times) in [("reading", reading), ("writing", writing)] {
        times.sort_unstable();
        report(&format!(
            "{name}: median {:?}, p99 {:?}, longest {:?}",
            times[500], times[990], times[999]
        ));
    }

    // Messages that never arrive leave a key behind for each, to read them with should they come.
    let last = (0..2_001).map(|_| contact.write("lost")).last();
    daemon
        .decrypt(&contact, &last.expect("written"))
        .expect("read");
    report(&format!(
        "after a gap of 2,000 messages: {}",
        session_bytes(&daemon, &contact)
    ));
    measure_group_keys();
    measure_prekeys();
    measure_older_sessions();
}

fn measure_older_sessions() {
    let mut daemon = Daemon::new();
    let mut contact = Contact::new();
    let peer = contact.peer();
    for _ in 0..4 {
        let bundle = contact.bundle();
        sessions::set_aside(&mut daemon.records, daemon.us.identity, peer.device).expect("set");
        sessions::start_session(
            &mut daemon.records,
            daemon.us,
            peer,
            &bundle,
            SystemTime::now(),
        )
        .expect("a session");
        let written = daemon.encrypt(&contact, "hello").expect("encrypted");
        contact.read(&written).expect("read");
        let answer = contact.write("hello to you");
        daemon.decrypt(&contact, &answer).expect("read");
    }
    report(&format!(
        "with three older sessions: {}",
        session_bytes(&daemon, &contact)
    ));
}

/// A member's sender key, which the groups of M3 will keep for each of them.
#[allow(
    clippy::default_trait_access,
    reason = "the library's Uuid cannot be named without depending on uuid"
)]
fn measure_group_keys() {
    let sender = address(ALEX, 1);
    let mut theirs = InMemSenderKeyStore::new();
    let mut ours = InMemSenderKeyStore::new();
    let handed_out = at_once(create_sender_key_distribution_message(
        &sender,
        Default::default(),
        &mut theirs,
        &mut random(),
    ))
    .expect("a distribution");
    at_once(process_sender_key_distribution_message(
        &sender,
        &handed_out,
        &mut ours,
    ))
    .expect("taken in");
    let size = |store: &mut InMemSenderKeyStore| {
        let record = at_once(store.load_sender_key(&sender, Default::default())).expect("read");
        record.expect("a key").serialize().expect("written").len()
    };
    report(&format!("a new sender key: {}", size(&mut ours)));

    let last = (0..2_001)
        .map(|_| {
            at_once(group_encrypt(
                &mut theirs,
                &sender,
                Default::default(),
                b"lost",
                &mut random(),
            ))
            .expect("encrypted")
        })
        .last();
    let message = last.expect("written");
    at_once(group_decrypt(message.serialized(), &mut ours, &sender)).expect("read");
    report(&format!(
        "a sender key after a gap of 2,000 messages: {}",
        size(&mut ours)
    ));
}

fn measure_prekeys() {
    let mut daemon = Daemon::new();
    daemon.supply();
    for kind in [
        KeyKind::OneTime,
        KeyKind::Signed,
        KeyKind::OneTimePostQuantum,
        KeyKind::LastResort,
    ] {
        let size = daemon
            .records
            .key_numbers(daemon.us.identity, kind)
            .expect("read")
            .first()
            .map(|&number| RecordKey::Key(daemon.us.identity, kind, number))
            .and_then(|key| daemon.records.record(key).expect("read"))
            .map(|content| content.len());
        report(&format!("a {kind:?} prekey: {size:?}"));
    }
}

/// What a contact's phone writes to a group: the key, once, and then each message.
fn group_writing(contact: &mut Contact, text: &str) -> (Vec<u8>, Vec<u8>) {
    let phone = address(ALEX, 1);
    let distribution = uuid::Uuid::from_bytes([3; 16]);
    let key = at_once(create_sender_key_distribution_message(
        &phone,
        distribution,
        &mut contact.store.sender_key_store,
        &mut random(),
    ))
    .expect("a key");
    let message = at_once(group_encrypt(
        &mut contact.store.sender_key_store,
        &phone,
        distribution,
        text.as_bytes(),
        &mut random(),
    ))
    .expect("encrypted");
    (key.serialized().to_vec(), message.serialized().to_vec())
}

#[test]
fn reads_a_group_message_with_the_key_its_sender_gave() {
    let mut records = MemoryRecords::default();
    let mut contact = Contact::new();
    let sender = contact.peer().device;
    let (key, message) = group_writing(&mut contact, "to the group");
    let read = |records: &mut MemoryRecords, from| sessions::decrypt_group(records, from, &message);
    let unheard = Err(StepFailure::Protocol(ProtocolFailure::Repairable));
    assert_eq!(read(&mut records, sender), unheard);

    sessions::take_sender_key(&mut records, sender, &key).expect("kept");

    // The key is that device's, and no other's.
    let other = PeerDevice {
        device: device(2),
        ..sender
    };
    assert_eq!(read(&mut records, other), unheard);
    assert_eq!(read(&mut records, sender), Ok(b"to the group".to_vec()));
    assert_eq!(
        read(&mut records, sender),
        Err(StepFailure::Protocol(ProtocolFailure::Duplicate))
    );
}

#[test]
fn refuses_a_forged_group_message_and_what_is_no_sender_key() {
    let mut records = MemoryRecords::default();
    let mut contact = Contact::new();
    let sender = contact.peer().device;
    let (key, mut message) = group_writing(&mut contact, "to the group");
    sessions::take_sender_key(&mut records, sender, &key).expect("kept");
    let malformed = Err(StepFailure::Protocol(ProtocolFailure::Malformed));

    // The last byte is of the signature.
    *message.last_mut().expect("a byte") ^= 1;
    assert_eq!(
        sessions::decrypt_group(&mut records, sender, &message).map(|_| ()),
        malformed
    );
    assert_eq!(
        sessions::take_sender_key(&mut records, sender, &[0; 40]),
        malformed
    );
}

#[test]
fn asks_for_a_group_message_again_without_naming_a_session() {
    let mut contact = Contact::new();
    let (_key, message) = group_writing(&mut contact, "lost");

    let request = retry_request(&message, Form::Group, 1, device(1)).expect("a request");

    let asked = read_retry_request(&request).expect("a request");
    assert_eq!(asked.ratchet_key, None);
}
