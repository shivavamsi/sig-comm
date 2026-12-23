mod records;

use std::pin::pin;
use std::task::{Context, Poll, Waker};
use std::time::SystemTime;

use libsignal_net::chat::server_requests::ProvisioningEvent;
use libsignal_net::chat::{ChatConnection, ConnectError};
use libsignal_net_chat::api::RequestError;
use libsignal_net_chat::api::messages::{
    AuthenticatedChatApi, MismatchedDeviceError, SingleOutboundUnsealedMessage,
    UnsealedMessageContents, UnsealedSendFailure,
};
use libsignal_protocol::ServiceId;
use libsignal_protocol::{
    CiphertextMessage, DecryptionErrorMessage, DeviceId, Fingerprint, GenericSignedPreKey,
    IdentityKeyPair, IdentityKeyStore, InMemSignalProtocolStore, KeyPair, KyberPreKeyRecord,
    KyberPreKeyStore, PreKeyBundle, PreKeyRecord, PreKeyStore, ProtocolAddress, SignedPreKeyRecord,
    SignedPreKeyStore, Timestamp, kem, message_decrypt, message_encrypt, process_prekey_bundle,
    sealed_sender_decrypt,
};
use proptest::prelude::*;
use rand::rngs::ThreadRng;
use sig_comm_signal::content::{decode_text, encode_text};
use sig_comm_signal::release::{LIBSIGNAL, SIGNAL_DESKTOP};
use toml_edit::{DocumentMut, Value};

use records::{direct_dependencies, exceptions, exists, read, releases, table, time};

const SAMPLE_TEXT: &str = "first line\n\nsecond: é, 漢字, 👩‍👩‍👧\r\n\ttail ";

struct Device {
    address: ProtocolAddress,
    store: InMemSignalProtocolStore,
}

fn ready<T>(future: impl Future<Output = T>) -> T {
    let mut context = Context::from_waker(Waker::noop());
    let Poll::Ready(output) = pin!(future).poll(&mut context) else {
        unreachable!("the in-memory stores never wait");
    };
    output
}

fn new_device(name: &str) -> Device {
    let identity = IdentityKeyPair::generate(&mut rand::rng());
    let device_number = DeviceId::new(1).expect("1 is a device number");
    Device {
        address: ProtocolAddress::new(name.to_owned(), device_number),
        store: InMemSignalProtocolStore::new(identity, 1).expect("an empty store"),
    }
}

fn publish_bundle(device: &mut Device) -> PreKeyBundle {
    let mut rng = rand::rng();
    let store = &mut device.store;
    let identity = ready(store.identity_store.get_identity_key_pair()).expect("an identity");

    let one_time = KeyPair::generate(&mut rng);
    let record = PreKeyRecord::new(1.into(), &one_time);
    ready(store.pre_key_store.save_pre_key(1.into(), &record)).expect("saves the pre-key");

    let signed = KeyPair::generate(&mut rng);
    let signed_signature = identity
        .private_key()
        .calculate_signature(&signed.public_key.serialize(), &mut rng)
        .expect("signs the pre-key");
    let timestamp = Timestamp::from_epoch_millis(0);
    let record = SignedPreKeyRecord::new(2.into(), timestamp, &signed, &signed_signature);
    ready(
        store
            .signed_pre_key_store
            .save_signed_pre_key(2.into(), &record),
    )
    .expect("saves the signed pre-key");

    let post_quantum = kem::KeyPair::generate(kem::KeyType::Kyber1024, &mut rng);
    let post_quantum_signature = identity
        .private_key()
        .calculate_signature(&post_quantum.public_key.serialize(), &mut rng)
        .expect("signs the post-quantum pre-key");
    let record =
        KyberPreKeyRecord::new(3.into(), timestamp, &post_quantum, &post_quantum_signature);
    ready(
        store
            .kyber_pre_key_store
            .save_kyber_pre_key(3.into(), &record),
    )
    .expect("saves the post-quantum pre-key");

    PreKeyBundle::new(
        1,
        device.address.device_id(),
        Some((1.into(), one_time.public_key)),
        2.into(),
        signed.public_key,
        signed_signature.into_vec(),
        3.into(),
        post_quantum.public_key,
        post_quantum_signature.into_vec(),
        *identity.identity_key(),
    )
    .expect("a complete bundle")
}

#[test]
fn encrypts_and_decrypts_one_message_offline() {
    let mut rng = rand::rng();
    let mut sender = new_device("sender");
    let mut recipient = new_device("recipient");
    let bundle = publish_bundle(&mut recipient);
    ready(process_prekey_bundle(
        &recipient.address,
        &sender.address,
        &mut sender.store.session_store,
        &mut sender.store.identity_store,
        &bundle,
        SystemTime::now(),
        &mut rng,
    ))
    .expect("starts a session");

    let encrypted = ready(message_encrypt(
        SAMPLE_TEXT.as_bytes(),
        &recipient.address,
        &sender.address,
        &mut sender.store.session_store,
        &mut sender.store.identity_store,
        SystemTime::now(),
        &mut rng,
    ))
    .expect("encrypts");
    assert!(matches!(
        encrypted,
        CiphertextMessage::PreKeySignalMessage(_)
    ));
    let visible = encrypted
        .serialize()
        .windows(b"first line".len())
        .any(|window| window == b"first line");
    assert!(!visible, "the text left the sender unencrypted");

    let decrypted = ready(message_decrypt(
        &encrypted,
        &sender.address,
        &recipient.address,
        &mut recipient.store.session_store,
        &mut recipient.store.identity_store,
        &mut recipient.store.pre_key_store,
        &recipient.store.signed_pre_key_store,
        &mut recipient.store.kyber_pre_key_store,
        &mut rng,
    ))
    .expect("decrypts");
    assert_eq!(decrypted, SAMPLE_TEXT.as_bytes());
}

#[test]
fn keeps_multiline_unicode_text_unchanged() {
    let content = encode_text(SAMPLE_TEXT, 1_800_000_000_000);
    assert_eq!(decode_text(&content).as_deref(), Some(SAMPLE_TEXT));
}

#[test]
fn writes_text_in_the_layout_other_signal_clients_read() {
    // Content.dataMessage = 1, DataMessage.body = 1 and DataMessage.timestamp = 7.
    let expected = [0x0a, 0x06, 0x0a, 0x02, b'h', b'i', 0x38, 0x01];
    assert_eq!(encode_text("hi", 1), expected);
}

#[test]
fn finds_no_text_in_other_or_broken_content() {
    let empty_content = [];
    let cut_short = [0x0a, 0x06, 0x0a];
    let null_message = [0x22, 0x00];
    for content in [&empty_content[..], &cut_short[..], &null_message[..]] {
        assert_eq!(decode_text(content), None, "{content:?}");
    }
}

#[test]
fn records_the_selected_pair() {
    let releases = releases();
    for pinned in [LIBSIGNAL, SIGNAL_DESKTOP] {
        let record = releases
            .iter()
            .find(|release| release.name == pinned.component)
            .unwrap_or_else(|| panic!("{} has no record", pinned.component));
        assert_eq!(record.version, pinned.version);
        assert_eq!(record.commit, pinned.commit);
        assert_eq!(record.published, pinned.published());
    }
    let commit = LIBSIGNAL.commit;
    let locked = format!("git+https://github.com/signalapp/libsignal?rev={commit}#{commit}");
    assert!(
        read("Cargo.lock").contains(&locked),
        "Cargo.lock does not use {commit}"
    );
}

#[test]
fn takes_signal_code_only_from_signal() {
    const SIGNAL_NAMES: [&str; 9] = [
        "boring",
        "boring-sys",
        "poksho",
        "signal-crypto",
        "spqr",
        "tokio-boring",
        "usernames",
        "zkcredential",
        "zkgroup",
    ];
    let lockfile = read("Cargo.lock");
    for package in lockfile.split("[[package]]").skip(1) {
        let value = |key: &str| {
            let line = package.lines().find_map(|line| line.strip_prefix(key));
            line.unwrap_or_default().trim_matches('"')
        };
        let (name, source) = (value("name = "), value("source = "));
        let official = name.starts_with("libsignal") || SIGNAL_NAMES.contains(&name);
        if official || source.starts_with("git+") {
            assert!(
                source.starts_with("git+https://github.com/signalapp/"),
                "{name} does not come from Signal: '{source}'"
            );
        }
    }
}

#[test]
fn reads_record_times_as_utc() {
    assert_eq!(time("1970-01-01T00:00:00Z"), SystemTime::UNIX_EPOCH);
    let leap_day = SystemTime::UNIX_EPOCH + std::time::Duration::from_hours(19_782 * 24);
    assert_eq!(time("2024-02-29T00:00:00Z"), leap_day);
}

proptest! {
    #[test]
    fn keeps_any_text_unchanged(text in any::<String>(), timestamp in any::<u64>()) {
        let content = encode_text(&text, timestamp);
        prop_assert_eq!(decode_text(&content), Some(text));
    }
}

#[test]
fn every_direct_dependency_is_pinned_exactly() {
    let dependencies = direct_dependencies();
    assert!(!dependencies.is_empty(), "cargo named no dependency");
    for dependency in dependencies {
        assert!(
            dependency.pin().is_some(),
            "{} is not pinned to one commit or version: '{}' from '{}'",
            dependency.name,
            dependency.requirement,
            dependency.source
        );
    }
}

#[test]
fn every_direct_dependency_has_a_complete_record() {
    let releases = releases();
    let vetting = table("Vetting");
    let mut recorded_names = vec![SIGNAL_DESKTOP.component.to_owned()];
    for dependency in direct_dependencies() {
        let is_libsignal = dependency
            .source
            .starts_with("git+https://github.com/signalapp/libsignal?");
        let record_name = if is_libsignal {
            LIBSIGNAL.component
        } else {
            &dependency.name
        };
        let release = releases
            .iter()
            .find(|release| release.name == record_name)
            .unwrap_or_else(|| panic!("{record_name} has no release record"));
        assert_eq!(dependency.pin(), Some(release.pin()), "{record_name}");
        recorded_names.push(record_name.to_owned());
    }
    for name in recorded_names {
        let record = vetting
            .iter()
            .find(|row| row[0] == name)
            .unwrap_or_else(|| panic!("{name} has no vetting record"));
        assert_eq!(record.len(), 7, "{name}");
        assert!(
            record.iter().all(|cell| !cell.is_empty()),
            "{name}: {record:?}"
        );
    }
}

/// What the check settings overlook: each ignored advisory and each crate with its own licenses.
fn overlooked_findings() -> Vec<(&'static str, String)> {
    ["deny.toml", ".cargo/audit.toml"]
        .into_iter()
        .filter(|file| exists(file))
        .flat_map(|file| overlooked_in(&read(file)))
        .collect()
}

fn overlooked_in(settings: &str) -> Vec<(&'static str, String)> {
    let settings: DocumentMut = settings.parse().expect("the settings are TOML");
    let lists = [
        ("advisory", "advisories", "ignore"),
        ("license", "licenses", "exceptions"),
    ];
    let mut overlooked = Vec::new();
    for (rule, section, key) in lists {
        let Some(list) = settings.get(section).and_then(|section| section.get(key)) else {
            continue;
        };
        let list = list.clone().into_value().ok();
        let entries = list.as_ref().and_then(Value::as_array);
        for entry in entries.expect("the setting is a list") {
            overlooked.push((rule, entry_name(entry).to_owned()));
        }
    }
    overlooked
}

/// An entry is an advisory ID, or a table that names an advisory or a crate.
fn entry_name(entry: &Value) -> &str {
    let named = || {
        let table = entry.as_inline_table()?;
        ["id", "crate", "name"]
            .into_iter()
            .find_map(|key| table.get(key)?.as_str())
    };
    entry
        .as_str()
        .or_else(named)
        .expect("an entry names an advisory or a crate")
}

#[test]
fn reads_overlooked_findings_in_every_spelling() {
    for settings in [
        "[advisories]\nignore=['RUSTSEC-2020-0071'] # why",
        "advisories.ignore = [\n  { id = \"RUSTSEC-2020-0071\", reason = \"[why]\" },\n]",
        "[[advisories.ignore]]\nid = \"RUSTSEC-2020-0071\"",
    ] {
        let expected = [("advisory", "RUSTSEC-2020-0071".to_owned())];
        assert_eq!(overlooked_in(settings), expected, "{settings}");
    }
    let relicensed = "[licenses]\nexceptions=[{allow=['GPL-2.0-only'],crate='prost'}]";
    let expected = [("license", "prost".to_owned())];
    assert_eq!(overlooked_in(relicensed), expected);
}

#[test]
fn every_overlooked_advisory_or_license_has_a_current_exception() {
    let exceptions = exceptions();
    for (rule, name) in overlooked_findings() {
        let is_recorded = exceptions
            .iter()
            .any(|exception| exception.name == name && exception.rule == rule);
        assert!(
            is_recorded,
            "{name} is overlooked without a '{rule}' exception"
        );
    }
}

#[test]
fn every_exception_is_complete_current_and_needed() {
    let releases = releases();
    let overlooked = overlooked_findings();
    for exception in exceptions() {
        let (name, rule) = (&exception.name, exception.rule.as_str());
        assert!(exception.revisit_by > SystemTime::now(), "expired: {name}");
        let is_needed = releases.iter().any(|release| exception.lets_adopt(release))
            || overlooked.contains(&(rule, name.clone()));
        assert!(is_needed, "nothing needs the '{rule}' exception for {name}");
    }
}

#[test]
fn declares_the_agpl_and_includes_its_full_text() {
    let manifest = read("Cargo.toml");
    assert!(
        manifest.contains("\nlicense = \"AGPL-3.0-only\"\n"),
        "no license is declared"
    );
    let text = read("LICENSE");
    for passage in [
        "GNU AFFERO GENERAL PUBLIC LICENSE",
        "Version 3, 19 November 2007",
        "13. Remote Network Interaction",
        "END OF TERMS AND CONDITIONS",
    ] {
        assert!(text.contains(passage), "LICENSE lacks '{passage}'");
    }
}

/// The message fields later specs read or write. A newer release must keep their numbers.
const NEEDED_FIELDS: [&str; 26] = [
    "Content.dataMessage = 1",
    "Content.syncMessage = 2",
    "Content.nullMessage = 4",
    "Content.decryptionErrorMessage = 8",
    "Content.pniSignatureMessage = 10",
    "DataMessage.body = 1",
    "DataMessage.attachments = 2",
    "DataMessage.flags = 4",
    "DataMessage.expireTimer = 5",
    "DataMessage.timestamp = 7",
    "DataMessage.isViewOnce = 14",
    "DataMessage.groupV2 = 15",
    "DataMessage.bodyRanges = 18",
    "DataMessage.expireTimerVersion = 23",
    "SyncMessage.sent = 1",
    "SyncMessage.Sent.timestamp = 2",
    "SyncMessage.Sent.message = 3",
    "SyncMessage.Sent.destinationServiceId = 7",
    "Envelope.type = 1",
    "Envelope.clientTimestamp = 5",
    "Envelope.sourceDeviceId = 7",
    "Envelope.content = 8",
    "Envelope.serverGuid = 9",
    "Envelope.serverTimestamp = 10",
    "Envelope.sourceServiceId = 11",
    "Envelope.destinationServiceId = 13",
];

/// Every field as `Message.name = number`. A `oneof` field belongs to the message around it.
fn message_fields(definitions: &str) -> Vec<String> {
    let mut open_blocks: Vec<(&str, &str)> = Vec::new();
    let mut fields = Vec::new();
    for line in definitions.lines() {
        let code = line.split("//").next().unwrap_or_default().trim();
        if let Some(head) = code.strip_suffix('{') {
            open_blocks.push(head.trim().split_once(' ').unwrap_or_default());
        } else if code == "}" {
            open_blocks.pop();
        } else {
            fields.extend(declared_field(code, &open_blocks));
        }
    }
    fields
}

fn declared_field(code: &str, open_blocks: &[(&str, &str)]) -> Option<String> {
    let (declaration, value) = code.split_once(" = ")?;
    let innermost = open_blocks
        .iter()
        .rfind(|(keyword, _)| *keyword != "oneof")?;
    if innermost.0 != "message" {
        return None;
    }
    let message: Vec<_> = open_blocks
        .iter()
        .filter(|(keyword, _)| *keyword == "message")
        .map(|(_, name)| *name)
        .collect();
    let name = declaration.split_whitespace().last()?;
    let number = value.split(|c: char| !c.is_ascii_digit()).next()?;
    Some(format!("{}.{name} = {number}", message.join(".")))
}

fn missing_fields(definitions: &str) -> Vec<&'static str> {
    let found = message_fields(definitions);
    NEEDED_FIELDS
        .into_iter()
        .filter(|needed| !found.iter().any(|field| field == needed))
        .collect()
}

#[test]
fn keeps_every_message_field_later_specs_need() {
    let definitions = read("crates/signal/protos/SignalService.proto");
    assert_eq!(missing_fields(&definitions), [] as [&str; 0]);
}

#[test]
fn flags_a_newer_release_that_moves_or_drops_a_needed_field() {
    let newer = "message DataMessage {\n  optional string body = 1;\n  \
        optional uint64 timestamp = 70; // moved\n  message Quote {\n    \
        optional uint32 flags = 4;\n  }\n}\n";
    let missing = missing_fields(newer);
    assert!(missing.contains(&"DataMessage.timestamp = 7"));
    assert!(
        missing.contains(&"DataMessage.flags = 4"),
        "a nested field counted"
    );
    assert!(!missing.contains(&"DataMessage.body = 1"));
}

#[test]
fn offers_every_encryption_function_later_specs_need() {
    // A release without one of these does not compile, which is how the monthly review finds out.
    let _ = (
        process_prekey_bundle::<ThreadRng>,
        message_encrypt::<ThreadRng>,
        message_decrypt::<ThreadRng>,
        sealed_sender_decrypt,
        DecryptionErrorMessage::for_original,
        Fingerprint::new,
        IdentityKeyPair::sign_alternate_identity::<ThreadRng>,
    );
}

#[test]
fn offers_every_network_function_later_specs_need() {
    // A release without one of these does not compile, which is how the monthly review finds out.
    let _ = (
        &libsignal_net::env::PROD,
        ChatConnection::finish_connect,
        ChatConnection::send,
        ChatConnection::disconnect,
        [ConnectError::AppExpired, ConnectError::DeviceDeregistered],
        size_of::<ProvisioningEvent>(),
    );
}

/// Type-checked but never run, because sending needs a live connection.
#[allow(dead_code, reason = "compiling it is the test")]
async fn sends_to_a_contact_and_to_our_own_devices<Marker, Chat, Contents>(
    chat: &Chat,
    contact: ServiceId,
    timestamp: Timestamp,
    messages: &[SingleOutboundUnsealedMessage<Contents>],
) -> (
    Result<(), RequestError<UnsealedSendFailure>>,
    Result<(), RequestError<MismatchedDeviceError>>,
)
where
    Chat: AuthenticatedChatApi<Marker> + Sync,
    Contents: UnsealedMessageContents,
{
    let to_contact = chat
        .send_message(contact, timestamp, messages, false, true)
        .await;
    let to_own_devices = chat.send_sync_message(timestamp, messages, true).await;
    (to_contact, to_own_devices)
}

#[test]
fn takes_the_boring_ssl_that_libsignal_pins() {
    let record = releases()
        .into_iter()
        .find(|release| release.name == "boring")
        .expect("boring has no release record");
    let source = format!(
        "source = \"git+https://github.com/signalapp/boring?tag={}#{}\"",
        record.version, record.commit
    );
    let lock = read("Cargo.lock");
    for package in ["boring", "boring-sys"] {
        let name = format!("\nname = \"{package}\"\n");
        let entries: Vec<_> = lock
            .split("[[package]]")
            .filter(|entry| entry.contains(&name))
            .collect();
        assert_eq!(entries.len(), 1, "{package} must be resolved once");
        assert!(
            entries.iter().all(|entry| entry.contains(&source)),
            "{package} is not the recorded commit"
        );
    }
}
