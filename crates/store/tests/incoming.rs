//! Waiting events, discard counts and what is known of each chat, saved with the message that
//! caused them.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::chat_timer::ChatTimer;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{Store, StoreError};
use support::{Folder, fill_to_the_last_page};

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let new = NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    };
    let link = store.activate(&new, at(0)).expect("linked");
    (folder, store, link)
}

fn contact(account: AccountId) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account,
        name: Name::parse(if account == ALEX { "alex" } else { "sam" }).expect("a name"),
        identity: Identity::from_bytes(&[1; 33]).expect("an identity"),
    }
}

fn event(number: u8, sender: AccountId, text: &str) -> IncomingEvent {
    IncomingEvent {
        id: EventId::from_bytes([number; 16]),
        server_id: ServerId::from_bytes([number; 16]),
        sender,
        approval: ApprovalId::from_bytes([3; 16]),
        sent_at: number.is_multiple_of(2).then(|| at(1)),
        received_at: at(u64::from(number)),
        text: TextMessage::new(text.to_owned()).expect("a text"),
    }
}

fn save(store: &mut Store, link: LinkNumber, events: &[IncomingEvent]) {
    for event in events {
        store
            .take_in(link, |change| change.save_event(event))
            .expect("stored")
            .expect("saved");
    }
}

fn counted(store: &Store) -> Vec<(DiscardReason, u64)> {
    store
        .discards()
        .expect("read")
        .into_iter()
        .map(|discard| (discard.reason, discard.count))
        .collect()
}

#[test]
fn gives_back_waiting_events_in_the_order_they_were_saved() {
    let (folder, mut store, link) = linked("order");
    let events = [
        event(9, ALEX, "first"),
        event(2, SAM, "second"),
        event(7, ALEX, &"é".repeat(32_768)),
    ];
    save(&mut store, link, &events);
    drop(store);

    assert_eq!(open(&folder).waiting_events(link), Ok(events.to_vec()));
}

#[test]
fn keeps_500_waiting_events_and_refuses_the_next() {
    let (_folder, mut store, link) = linked("events-full");
    let all: Vec<_> = (0..500_u16)
        .map(|number| {
            let mut event = event(1, ALEX, "x");
            let mut id = [0; 16];
            id[..2].copy_from_slice(&number.to_be_bytes());
            event.server_id = ServerId::from_bytes(id);
            event
        })
        .collect();
    save(&mut store, link, &all);

    let next = event(9, ALEX, "one too many");
    let outcome = store.take_in(link, |change| {
        change.remember(next.server_id, at(9))?;
        change.save_event(&next)
    });

    assert_eq!(
        outcome,
        Err(StoreError::LimitReached(Collection::IncomingMessages))
    );
    assert!(
        !store
            .has_delivery(link, next.server_id, at(10))
            .expect("read")
    );
}

#[test]
fn takes_in_nothing_new_once_the_budget_is_reached() {
    let (_folder, mut store, link) = linked("full");
    fill_to_the_last_page(&mut store);

    // Large enough to need room of its own.
    let large = event(1, ALEX, &"x".repeat(65_536));
    let outcome = store.take_in(link, |change| change.save_event(&large));

    assert_eq!(outcome, Err(StoreError::Full));
    // A count of what was dropped still fits, so that nothing is dropped unrecorded.
    store
        .record_discard(DiscardReason::Unreadable, at(1))
        .expect("counted");
}

#[test]
fn counts_discards_by_reason_with_the_last_time_and_keeps_them_over_a_relink() {
    let (folder, mut store, link) = linked("counts");
    store
        .take_in(link, |change| {
            change.count_discard(DiscardReason::Unsupported, at(1))?;
            change.count_discard(DiscardReason::Unsupported, at(2))
        })
        .expect("stored")
        .expect("counted");
    store
        .record_discard(DiscardReason::RateLimited, at(3))
        .expect("counted");
    drop(store);

    let store = open(&folder);

    assert_eq!(
        counted(&store),
        [
            (DiscardReason::RateLimited, 1),
            (DiscardReason::Unsupported, 2)
        ]
    );
    assert_eq!(store.discards().expect("read")[1].last, at(2));
}

#[test]
fn keeps_each_chats_timer_and_each_senders_times() {
    let (folder, mut store, link) = linked("chats");
    let timer = ChatTimer {
        seconds: 3_600,
        version: 7,
    };
    let accepted = [at(1), at(2)];
    store
        .take_in(link, |change| {
            assert_eq!(change.chat_timer(ALEX)?, None);
            assert_eq!(change.accepted_times(ALEX)?, []);
            change.save_chat_timer(ALEX, timer)?;
            change.save_accepted_times(ALEX, &accepted)
        })
        .expect("stored")
        .expect("saved");
    drop(store);

    let mut store = open(&folder);

    assert_eq!(store.chat_timer(link, ALEX), Ok(Some(timer)));
    assert_eq!(store.chat_timer(link, SAM), Ok(None));
    store
        .take_in(link, |change| {
            assert_eq!(change.accepted_times(ALEX)?, accepted);
            Ok::<_, StoreError>(())
        })
        .expect("stored")
        .expect("read");
}

/// Alex and Sam are contacts with a timer each and events that wait.
fn two_chats(name: &str) -> (Folder, Store, LinkNumber) {
    let (folder, mut store, link) = linked(name);
    for account in [ALEX, SAM] {
        store.approve(link, &contact(account)).expect("approved");
        store
            .take_in(link, |change| {
                change.save_chat_timer(
                    account,
                    ChatTimer {
                        seconds: 0,
                        version: 1,
                    },
                )?;
                change.save_accepted_times(account, &[at(1)])
            })
            .expect("stored")
            .expect("saved");
    }
    let large = "x".repeat(65_536);
    let events: Vec<_> = (0..40)
        .map(|number| event(number, if number < 30 { ALEX } else { SAM }, &large))
        .collect();
    save(&mut store, link, &events);
    (folder, store, link)
}

fn senders(store: &Store, link: LinkNumber) -> Vec<AccountId> {
    store
        .waiting_events(link)
        .expect("read")
        .into_iter()
        .map(|event| event.sender)
        .collect()
}

#[test]
fn discards_what_waits_and_forgets_the_chat_when_trust_is_removed() {
    let (_folder, mut store, link) = two_chats("untrust");

    store.remove_contact(link, ALEX, at(50)).expect("removed");

    assert_eq!(senders(&store, link), [SAM; 10]);
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 30)]);
    assert_eq!(store.chat_timer(link, ALEX), Ok(None));
    assert!(store.chat_timer(link, SAM).expect("read").is_some());
    store
        .take_in(link, |change| {
            assert_eq!(change.accepted_times(ALEX)?, []);
            // What was handled stays known, so a repeat cannot bring it back.
            assert!(!change.is_duplicate(ServerId::from_bytes([1; 16]), at(51))?);
            Ok::<_, StoreError>(())
        })
        .expect("stored")
        .expect("read");
}

#[test]
fn discards_what_waits_when_a_contact_is_suspended() {
    let (_folder, mut store, link) = two_chats("suspend");
    let seen = Identity::from_bytes(&[2; 33]).expect("an identity");

    store
        .suspend(link, OURS, SAM, seen, at(50))
        .expect("suspended");

    assert_eq!(senders(&store, link), [ALEX; 30]);
    assert_eq!(counted(&store), [(DiscardReason::Withdrawn, 10)]);
}

#[test]
fn sweeps_away_what_waits_from_anyone_no_longer_trusted() {
    let (_folder, mut store, link) = two_chats("sweep");
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.delete_record(Collection::Contacts, &link.key(ALEX.bytes()))
        })
        .expect("removed without the sweep");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");

    assert_eq!(senders(&store, link), [SAM; 10]);
}

#[test]
fn sweeps_away_what_waits_from_a_contact_whose_suspension_was_saved_without_it() {
    let (_folder, mut store, link) = two_chats("sweep-suspended");
    // As a stop between saving a suspension and discarding what waits would leave it.
    let key = Store::suspension_key(OURS, SAM);
    store
        .write(sig_comm_store::Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Suspensions, &key, &[2; 33])
        })
        .expect("suspended without the sweep");

    store.withdraw_untrusted(link, OURS, at(50)).expect("swept");

    assert_eq!(senders(&store, link), [ALEX; 30]);
}

#[test]
fn keeps_nothing_of_a_step_that_panics_and_stays_usable() {
    let (_folder, mut store, link) = linked("panics");

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        store.take_in(link, |change| -> Result<(), StoreError> {
            change.save_event(&event(1, ALEX, "half done"))?;
            panic!("a defect put there by a test");
        })
    }));

    assert!(outcome.is_err());
    assert_eq!(store.waiting_events(link), Ok(Vec::new()));
    save(&mut store, link, &[event(2, ALEX, "afterwards")]);
    assert_eq!(store.waiting_events(link).map(|events| events.len()), Ok(1));
}
