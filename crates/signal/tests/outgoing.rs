//! What the daemon writes, encrypted on its records and submitted, as the devices it is meant for
//! read it with Signal's library.

mod memory_records;

use std::time::SystemTime;

use libsignal_protocol::IdentityKeyPair;
use memory_records::MemoryRecords;
use rand::TryRngCore as _;
use sig_comm_core::account::{Credentials, DeviceId};
use sig_comm_core::formatting::{Style, StyleRange};
use sig_comm_core::group::GroupKey;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::{OurIdentity, PeerDevice, ProtocolRecords, RecordKey};
use sig_comm_core::send_state::Quoted;
use sig_comm_core::signal_service::{SignalConnection, SignalRequests, SignalService};
use sig_comm_core::submission::{DeviceMessage, Submission};
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_signal::content::{GroupContext, group_copy, group_text, outgoing_text, sent_copy};
use sig_comm_signal::identity::phone_link;
use sig_comm_signal::sessions::{self, Peer, Unwritten, Us};
use sig_comm_signal::simulation::{
    Received, SimulatedRequests, SimulatedSignal, is_phone_link, our_identity, our_identity_keys,
};
use sig_comm_signal::sync::copy_for_our_devices;

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const OUR_PHONE_NUMBER_ID: AccountId = AccountId::from_bytes([0xbb; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SENT: u64 = 1_798_000_000_123;

struct Daemon {
    records: MemoryRecords,
    phone_number_keys: IdentityKeyPair,
    requests: SimulatedRequests,
}

const US: Us = Us {
    identity: OurIdentity::Account,
    account: OURS,
    device: DeviceId::new(2).expect("a device"),
};

async fn linked(signal: &SimulatedSignal) -> (Daemon, impl SignalConnection) {
    let phone_number_keys = IdentityKeyPair::generate(&mut rand::rngs::OsRng.unwrap_err());
    let mut records = MemoryRecords::default();
    for (key, content) in [
        (
            RecordKey::Identity(OurIdentity::Account),
            our_identity_keys(),
        ),
        (
            RecordKey::Identity(OurIdentity::Phone),
            phone_number_keys.serialize().into_vec(),
        ),
        (
            RecordKey::RegistrationId(OurIdentity::Account),
            1_u32.to_be_bytes().to_vec(),
        ),
    ] {
        records.save(key, &content).expect("saved");
    }
    let credentials = Credentials {
        account: OURS,
        device: US.device,
        password: "password".to_owned(),
    };
    let connection = signal.connect(&credentials).await.expect("connected");
    let daemon = Daemon {
        records,
        phone_number_keys,
        requests: connection.requests(),
    };
    (daemon, connection)
}

impl Daemon {
    /// Starts a session with the first device of `account` and writes `plaintext` to it.
    async fn writes(&mut self, account: AccountId, plaintext: &[u8]) -> SubmissionAnswer {
        let bundles = self.requests.device_keys(account).await.expect("listed");
        let bundle = &bundles[0];
        let device = PeerDevice {
            account,
            device: bundle.device,
        };
        let peer = Peer {
            device,
            identity: bundle.identity,
        };
        let now = SystemTime::now();
        sessions::start_session(&mut self.records, US, peer, bundle, now).expect("a session");
        let encrypted =
            sessions::encrypt(&mut self.records, US, peer, plaintext, now).expect("encrypted");
        let registration_id =
            sessions::remote_registration_id(&mut self.records, US.identity, device)
                .expect("read")
                .expect("a session");
        let message = DeviceMessage {
            device: bundle.device,
            registration_id,
            kind: encrypted.kind,
            content: encrypted.content,
        };
        let submission = Submission {
            destination: account,
            sent_milliseconds: SENT,
            messages: vec![message],
        };
        self.requests.submit(submission).await
    }
}

fn read_by_first_device(text: &str) -> Received {
    Received {
        styles: Vec::new(),
        quoted: None,
        device: 1,
        sent_milliseconds: SENT,
        copy_of_message_to: None,
        text: text.to_owned(),
        timer_version: Some(3),
        phone_link: None,
        group: None,
    }
}

#[tokio::test]
async fn writes_a_text_the_contact_reads_with_its_time_and_timer_version() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let alex = signal.contact(ALEX);
    let (mut daemon, _connection) = linked(&signal).await;
    let content = outgoing_text("hello", &[], SENT, 3, None, None);

    let answer = daemon.writes(ALEX, &content).await;

    assert_eq!(answer, SubmissionAnswer::Accepted);
    assert_eq!(alex.reads(), [read_by_first_device("hello")]);
    // Padded as Signal's apps pad, so that its length says little.
    assert_eq!(content.len() % 80, 79);
}

#[tokio::test]
async fn ties_the_phone_number_to_the_account_when_asked_to() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let alex = signal.contact(ALEX);
    let (mut daemon, _connection) = linked(&signal).await;
    let link = phone_link(&daemon.records, OUR_PHONE_NUMBER_ID).expect("signed");

    let content = outgoing_text("hello", &[], SENT, 3, None, Some(&link));
    daemon.writes(ALEX, &content).await;

    let (phone_number_id, signature) = alex.reads()[0].phone_link.clone().expect("a link");
    assert_eq!(phone_number_id, OUR_PHONE_NUMBER_ID.bytes());
    let phone_number_identity = daemon.phone_number_keys.identity_key().serialize();
    assert!(is_phone_link(
        &phone_number_identity,
        our_identity().bytes(),
        &signature
    ));
}

#[tokio::test]
async fn shows_the_phone_what_was_sent_and_to_whom() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let phone = signal.own_phone(OURS);
    let (mut daemon, _connection) = linked(&signal).await;

    let answer = daemon
        .writes(OURS, &sent_copy(ALEX, "hello", &[], SENT, 3, None))
        .await;

    assert_eq!(answer, SubmissionAnswer::Accepted);
    let copy = Received {
        copy_of_message_to: Some(ALEX),
        ..read_by_first_device("hello")
    };
    assert_eq!(phone.reads(), [copy]);
}

#[tokio::test]
async fn quotes_a_message_by_its_author_and_time_alone() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let alex = signal.contact(ALEX);
    let phone = signal.own_phone(OURS);
    let (mut daemon, _connection) = linked(&signal).await;
    let quoted = Some(Quoted {
        author: ALEX,
        sent_milliseconds: SENT - 1_000,
    });

    let content = outgoing_text("hello", &[], SENT, 3, quoted, None);
    daemon.writes(ALEX, &content).await;
    daemon
        .writes(OURS, &sent_copy(ALEX, "hello", &[], SENT, 3, quoted))
        .await;

    assert_eq!(alex.reads()[0].quoted, quoted);
    assert_eq!(phone.reads()[0].quoted, quoted);
}

#[tokio::test]
async fn shows_each_style_where_it_applies() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let alex = signal.contact(ALEX);
    let phone = signal.own_phone(OURS);
    let (mut daemon, _connection) = linked(&signal).await;
    let styles = [
        Style::Bold,
        Style::Italic,
        Style::Strikethrough,
        Style::Monospace,
        Style::Spoiler,
    ]
    .iter()
    .zip(0..)
    .map(|(&style, start)| StyleRange {
        style,
        start,
        length: 1,
    })
    .collect::<Vec<_>>();

    let content = outgoing_text("hello", &styles, SENT, 3, None, None);
    daemon.writes(ALEX, &content).await;
    daemon
        .writes(OURS, &sent_copy(ALEX, "hello", &styles, SENT, 3, None))
        .await;

    assert_eq!(alex.reads()[0].styles, styles);
    assert_eq!(phone.reads()[0].styles, styles);
}

#[tokio::test]
async fn copies_a_sent_message_to_every_other_device_of_ours() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let phone = signal.own_phone(OURS);
    phone.registers_device(3, 5_555);
    let (mut daemon, _connection) = linked(&signal).await;
    for bundle in daemon.requests.device_keys(OURS).await.expect("listed") {
        if bundle.device == US.device {
            continue;
        }
        let device = PeerDevice {
            account: OURS,
            device: bundle.device,
        };
        let peer = Peer {
            device,
            identity: bundle.identity,
        };
        sessions::start_session(&mut daemon.records, US, peer, &bundle, SystemTime::now())
            .expect("a session");
    }

    let content = sent_copy(ALEX, "hello", &[], SENT, 3, None);
    let messages = copy_for_our_devices(&mut daemon.records, US, &content, SystemTime::now())
        .expect("written");
    let devices: Vec<u8> = messages
        .iter()
        .map(|message| message.device.number())
        .collect();
    let answer = daemon
        .requests
        .submit(Submission {
            destination: OURS,
            sent_milliseconds: SENT,
            messages,
        })
        .await;

    assert_eq!(devices, [1, 3]);
    assert_eq!(answer, SubmissionAnswer::Accepted);
    let read: Vec<(u8, Option<AccountId>)> = phone
        .reads()
        .iter()
        .map(|message| (message.device, message.copy_of_message_to))
        .collect();
    assert_eq!(read, [(1, Some(ALEX)), (3, Some(ALEX))]);
}

#[tokio::test]
async fn never_writes_to_the_device_it_writes_from() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let phone = signal.own_phone(OURS);
    phone.registers_device(US.device.number(), 5_555);
    let (mut daemon, _connection) = linked(&signal).await;
    for bundle in daemon.requests.device_keys(OURS).await.expect("listed") {
        let device = PeerDevice {
            account: OURS,
            device: bundle.device,
        };
        let peer = Peer {
            device,
            identity: bundle.identity,
        };
        sessions::start_session(&mut daemon.records, US, peer, &bundle, SystemTime::now())
            .expect("a session");
    }

    let messages =
        copy_for_our_devices(&mut daemon.records, US, b"copy", SystemTime::now()).expect("written");

    let devices: Vec<u8> = messages
        .iter()
        .map(|message| message.device.number())
        .collect();
    assert_eq!(devices, [1]);
}

#[test]
fn writes_no_copy_without_a_session_with_another_device_of_ours() {
    let mut records = MemoryRecords::default();
    records
        .save(
            RecordKey::Identity(OurIdentity::Account),
            &our_identity_keys(),
        )
        .expect("saved");

    let written = copy_for_our_devices(&mut records, US, b"copy", SystemTime::now());

    assert_eq!(written, Err(Unwritten::NoSession));
}

#[test]
fn has_no_registration_id_without_a_session() {
    let mut records = MemoryRecords::default();
    let device = PeerDevice {
        account: ALEX,
        device: DeviceId::new(1).expect("a device"),
    };

    assert_eq!(
        sessions::remote_registration_id(&mut records, OurIdentity::Account, device),
        Ok(None)
    );
}

#[tokio::test]
async fn writes_a_group_message_to_a_member_and_copies_it_to_the_phone() {
    let signal = SimulatedSignal::new(SystemTime::now);
    let alex = signal.contact(ALEX);
    let phone = signal.own_phone(OURS);
    let (mut daemon, _connection) = linked(&signal).await;
    let group = GroupContext {
        key: GroupKey::from_bytes([7; 32]),
        revision: 4,
    };

    daemon
        .writes(ALEX, &group_text("hello", &[], SENT, None, None, group))
        .await;
    daemon
        .writes(OURS, &group_copy(&[ALEX], "hello", &[], SENT, None, group))
        .await;

    let in_group = Received {
        timer_version: None,
        group: Some((vec![7; 32], 4)),
        ..read_by_first_device("hello")
    };
    assert_eq!(alex.reads(), std::slice::from_ref(&in_group));
    // A copy to a group names no one account that it was written to.
    assert_eq!(phone.reads(), [in_group]);
}
