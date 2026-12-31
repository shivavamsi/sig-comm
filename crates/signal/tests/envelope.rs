#![allow(clippy::panic, reason = "a test fails by panicking")]

//! Reading an envelope as far as can be done without a session, however it was damaged.

use std::time::SystemTime;

use proptest::prelude::*;
use prost::Message;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::MAXIMUM_ENVELOPE_BYTES;
use sig_comm_core::link::AccountId;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::signal_service::SignalService;
use sig_comm_signal::envelope::{self, Address, Delivery, Form, Malformed, Origin};
use sig_comm_signal::sessions::MessageKind;
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal, our_identity_keys};

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const US: AccountId = AccountId::from_bytes([0xa1; 16]);

/// The fields of Signal's envelope that are read, so that a test can change them.
#[derive(Clone, PartialEq, Message)]
struct Wire {
    #[prost(int32, optional, tag = "1")]
    kind: Option<i32>,
    #[prost(uint64, optional, tag = "5")]
    client_timestamp: Option<u64>,
    #[prost(uint32, optional, tag = "7")]
    source_device: Option<u32>,
    #[prost(bytes = "vec", optional, tag = "8")]
    content: Option<Vec<u8>>,
    #[prost(string, optional, tag = "9")]
    server_guid: Option<String>,
    #[prost(uint64, optional, tag = "10")]
    server_timestamp: Option<u64>,
    #[prost(string, optional, tag = "11")]
    source: Option<String>,
    #[prost(string, optional, tag = "13")]
    destination: Option<String>,
    #[prost(bytes = "vec", optional, tag = "20")]
    destination_binary: Option<Vec<u8>>,
    #[prost(bytes = "vec", optional, tag = "21")]
    server_guid_binary: Option<Vec<u8>>,
}

fn alex() -> (SimulatedSignal, SimulatedContact) {
    let signal = SimulatedSignal::new(SystemTime::now);
    let contact = signal.contact(ALEX);
    (signal, contact)
}

fn open(signal: &SimulatedSignal, envelope: &[u8]) -> Result<Delivery, Malformed> {
    envelope::open(envelope, &our_identity_keys(), &signal.trust_roots()).expect("our key is read")
}

/// A later message from Alex with `change` made to it.
fn changed(change: impl FnOnce(&mut Wire)) -> Result<Delivery, Malformed> {
    let (signal, alex) = alex();
    let mut wire = Wire::decode(alex.later_message().as_slice()).expect("an envelope");
    change(&mut wire);
    open(&signal, &wire.encode_to_vec())
}

fn form_of(delivery: Delivery) -> Form {
    match delivery.origin {
        Origin::Message(message) => message.form,
        other => panic!("no message: {other:?}"),
    }
}

#[test]
fn tells_the_form_the_device_and_the_content_of_each_kind_of_message() {
    let (signal, alex) = alex();
    let read = |envelope: Vec<u8>| form_of(open(&signal, &envelope).expect("well formed"));

    assert_eq!(
        read(alex.first_message()),
        Form::Session(MessageKind::FirstInSession)
    );
    assert_eq!(
        read(alex.later_message()),
        Form::Session(MessageKind::InSession)
    );
    assert_eq!(read(alex.decryption_error()), Form::Plaintext);
    // A sealed message says what it is inside the seal.
    assert_eq!(
        read(alex.sealed_message()),
        Form::Session(MessageKind::InSession)
    );
    let delivery = open(&signal, &alex.later_message()).expect("well formed");
    let Origin::Message(message) = delivery.origin else {
        panic!("no message");
    };
    assert_eq!(message.device.number(), 1);
    assert_ne!(message.content.len(), 0);
    assert!(delivery.sent_milliseconds.is_some());
}

#[test]
fn gives_each_delivery_signals_own_id_in_either_form() {
    let binary = changed(|wire| wire.server_guid_binary = Some(vec![7; 16])).expect("well formed");
    assert_eq!(binary.server_id, ServerId::from_bytes([7; 16]));

    let written = changed(|wire| {
        wire.server_guid_binary = None;
        wire.server_guid = Some("07070707-0707-0707-0707-070707070707".to_owned());
    })
    .expect("well formed");
    assert_eq!(written.server_id, ServerId::from_bytes([7; 16]));

    // As in Signal's apps, the binary form wins.
    let both = changed(|wire| {
        wire.server_guid_binary = Some(vec![8; 16]);
        wire.server_guid = Some("07070707-0707-0707-0707-070707070707".to_owned());
    })
    .expect("well formed");
    assert_eq!(both.server_id, ServerId::from_bytes([8; 16]));
}

#[test]
fn refuses_an_envelope_without_a_usable_server_id() {
    for (binary, written) in [
        (None, None),
        (Some(vec![7; 15]), None),
        (Some(vec![7; 17]), None),
        (None, Some("not an ID".to_owned())),
        (None, Some(String::new())),
    ] {
        let outcome = changed(|wire| {
            wire.server_guid_binary = binary.clone();
            wire.server_guid = written.clone();
        });
        assert_eq!(outcome, Err(Malformed), "{binary:?} {written:?}");
    }
}

#[test]
fn says_which_of_our_identities_was_written_to() {
    let to = |destination: Option<String>, binary: Option<Vec<u8>>| {
        changed(|wire| {
            wire.destination = destination;
            wire.destination_binary = binary;
        })
        .map(|delivery| delivery.addressed_to)
    };
    let phone_number = [&[1_u8], US.bytes().as_slice()].concat();

    assert_eq!(to(None, None), Ok(Address::Unstated));
    assert_eq!(to(Some(US.to_string()), None), Ok(Address::Account(US)));
    assert_eq!(
        to(None, Some(US.bytes().to_vec())),
        Ok(Address::Account(US))
    );
    assert_eq!(
        to(Some(format!("PNI:{US}")), None),
        Ok(Address::PhoneNumber(US))
    );
    assert_eq!(to(None, Some(phone_number)), Ok(Address::PhoneNumber(US)));
    assert_eq!(to(Some("nobody".to_owned()), None), Err(Malformed));
    assert_eq!(to(None, Some(vec![3; 5])), Err(Malformed));
}

#[test]
fn names_no_one_for_a_source_it_cannot_accept() {
    for change in [
        (|wire: &mut Wire| wire.source = Some(format!("PNI:{ALEX}"))) as fn(&mut Wire),
        |wire| wire.source = None,
        |wire| wire.source_device = None,
        |wire| wire.source_device = Some(0),
        |wire| wire.source_device = Some(128),
        |wire| wire.source_device = Some(257),
    ] {
        let delivery = changed(change).expect("well formed");
        assert_eq!(delivery.origin, Origin::Unidentified);
    }
}

#[test]
fn refuses_an_unknown_kind_of_envelope() {
    for kind in [None, Some(0), Some(2), Some(7), Some(99)] {
        assert_eq!(changed(|wire| wire.kind = kind), Err(Malformed), "{kind:?}");
    }
}

#[test]
fn reads_an_envelope_of_256_kib_and_no_larger() {
    let (signal, alex) = alex();
    let wire = Wire::decode(alex.later_message().as_slice()).expect("an envelope");
    let of_size = |bytes: usize| {
        let mut wire = wire.clone();
        // Room for the content's own tag and length is found by trying.
        let other = {
            wire.content = None;
            wire.encoded_len()
        };
        let mut length = bytes - other - 4;
        wire.content = Some(vec![0; length]);
        while wire.encoded_len() > bytes {
            length -= 1;
            wire.content = Some(vec![0; length]);
        }
        assert_eq!(wire.encoded_len(), bytes);
        wire.encode_to_vec()
    };

    assert!(open(&signal, &of_size(MAXIMUM_ENVELOPE_BYTES)).is_ok());
    assert_eq!(
        open(&signal, &of_size(MAXIMUM_ENVELOPE_BYTES + 1)),
        Err(Malformed)
    );
}

#[test]
fn refuses_bytes_that_nest_without_end() {
    let (signal, _) = alex();
    // Each byte opens a group inside the last one.
    let nested = vec![0x0b; MAXIMUM_ENVELOPE_BYTES];
    assert_eq!(open(&signal, &nested), Err(Malformed));
}

#[test]
fn refuses_an_empty_envelope() {
    let (signal, _) = alex();
    assert_eq!(open(&signal, &[]), Err(Malformed));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn reads_any_bytes_without_failing(bytes in proptest::collection::vec(any::<u8>(), 0..2_048)) {
        let (signal, _) = alex();
        let _outcome = open(&signal, &bytes);
    }

    #[test]
    fn reads_a_damaged_message_without_failing(
        sealed in any::<bool>(),
        damage in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..8),
    ) {
        let (signal, alex) = alex();
        let mut message = if sealed {
            alex.sealed_message()
        } else {
            alex.first_message()
        };
        for (place, byte) in damage {
            let place = place % message.len();
            message[place] = byte;
        }
        let _outcome = open(&signal, &message);
    }
}

fn number_of(signal: &SimulatedSignal, envelope: &[u8]) -> Option<PhoneNumber> {
    match open(signal, envelope).expect("an envelope").origin {
        Origin::Message(message) => message.phone_number,
        other => panic!("no message: {other:?}"),
    }
}

#[test]
fn takes_a_number_only_from_a_certificate_signals_server_signed() {
    let (signal, alex) = alex();
    let longest = "+123456789012345";

    let signed = number_of(&signal, &alex.sealed_message_with_number(longest));

    assert_eq!(signed.as_ref().map(PhoneNumber::as_str), Some(longest));
    for envelope in [
        alex.sealed_message(),
        alex.later_message(),
        alex.sealed_message_with_number("+1234567890123456"),
        alex.sealed_message_with_number("12025550123"),
        alex.sealed_message_with_number("+1 202 555 0123"),
    ] {
        assert_eq!(number_of(&signal, &envelope), None);
    }
    for refused in [
        alex.sealed_with_expired_certificate(),
        alex.sealed_by_another_server(),
    ] {
        let delivery = open(&signal, &refused).expect("an envelope");
        assert_eq!(delivery.origin, Origin::Unidentified);
    }
}
