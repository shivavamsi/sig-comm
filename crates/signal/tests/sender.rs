use std::time::SystemTime;

use sig_comm_core::link::AccountId;
use sig_comm_core::signal_service::SignalService;
use sig_comm_signal::envelope::{self, Origin, OurKeyUnreadable};
use sig_comm_signal::sender::{Sender, production_trust_roots};
use sig_comm_signal::simulation::{SimulatedContact, SimulatedSignal, our_identity_keys};

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);

fn alex() -> (SimulatedSignal, SimulatedContact) {
    let signal = SimulatedSignal::new(SystemTime::now);
    let contact = signal.contact(ALEX);
    (signal, contact)
}

/// Who an envelope is from, as far as that can be told.
#[derive(Debug, PartialEq, Eq)]
enum From {
    Sender(Sender),
    Receipt,
    Unidentified,
    Malformed,
}

fn read(signal: &SimulatedSignal, bytes: &[u8]) -> From {
    let opened = envelope::open(bytes, &our_identity_keys(), &signal.trust_roots());
    match opened.expect("our key is read") {
        Ok(delivery) => match delivery.origin {
            Origin::Message(message) => From::Sender(message.sender),
            Origin::Receipt => From::Receipt,
            Origin::Unidentified => From::Unidentified,
        },
        Err(_) => From::Malformed,
    }
}

fn from_alex(identity: Option<&SimulatedContact>) -> From {
    From::Sender(Sender {
        account: ALEX,
        identity: identity.map(SimulatedContact::identity),
    })
}

#[test]
fn names_the_sender_of_a_sealed_message_by_its_certificate() {
    let (signal, alex) = alex();
    assert_eq!(
        read(&signal, &alex.sealed_message()),
        from_alex(Some(&alex))
    );
}

#[test]
fn takes_the_sender_of_an_unsealed_message_from_signals_server() {
    let (signal, alex) = alex();

    // A first message carries the sender's identity, a later one does not.
    assert_eq!(read(&signal, &alex.first_message()), from_alex(Some(&alex)));
    assert_eq!(read(&signal, &alex.later_message()), from_alex(None));
    assert_eq!(read(&signal, &alex.decryption_error()), from_alex(None));
}

#[test]
fn takes_a_delivery_receipt_for_no_message() {
    let (signal, alex) = alex();
    assert_eq!(read(&signal, &alex.delivery_receipt()), From::Receipt);
}

#[test]
fn does_not_believe_an_expired_or_foreign_certificate() {
    let (signal, alex) = alex();

    assert_eq!(
        read(&signal, &alex.sealed_with_expired_certificate()),
        From::Unidentified
    );
    assert_eq!(
        read(&signal, &alex.sealed_by_another_server()),
        From::Unidentified
    );
    // Without Signal's time there is nothing to judge the certificate by.
    assert_eq!(
        read(&signal, &alex.sealed_without_a_time()),
        From::Unidentified
    );
}

#[test]
fn cannot_open_what_was_sealed_for_someone_else() {
    let (signal, alex) = alex();
    let (_, someone_else) = {
        let other = SimulatedSignal::new(SystemTime::now);
        let contact = other.contact(AccountId::from_bytes([0x2b; 16]));
        (other, contact)
    };

    assert_eq!(
        read(&signal, &alex.sealed_for(someone_else.identity())),
        From::Unidentified
    );
}

#[test]
fn refuses_a_source_that_is_not_an_account() {
    let (signal, alex) = alex();
    assert_eq!(
        read(&signal, &alex.message_from_a_phone_number_identity()),
        From::Unidentified
    );
}

#[test]
fn takes_unreadable_bytes_for_no_one() {
    let (signal, alex) = alex();
    let sealed = alex.sealed_message();
    for bytes in [
        Vec::new(),
        vec![0xff; 40],
        sealed[..sealed.len() / 2].to_vec(),
    ] {
        assert_eq!(read(&signal, &bytes), From::Malformed);
    }
}

#[test]
fn does_not_judge_anyone_while_our_own_key_is_unreadable() {
    let (signal, alex) = alex();
    assert_eq!(
        envelope::open(&alex.sealed_message(), b"damaged", &signal.trust_roots()),
        Err(OurKeyUnreadable)
    );
}

#[test]
fn trusts_the_two_roots_signal_ships() {
    let roots = production_trust_roots();
    assert_eq!(roots.len(), 2);
    for root in roots {
        assert!(libsignal_protocol::PublicKey::deserialize(&root).is_ok());
    }
}
