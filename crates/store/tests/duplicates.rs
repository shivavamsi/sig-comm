//! Deliveries already handled are known again, within fixed limits and without their content.

mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::{
    Collection, DEFAULT_DATA_BUDGET_BYTES, DUPLICATE_WINDOW, MAXIMUM_TRANSACTION_CHANGES,
};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_store::{Store, StoreError};
use support::Folder;

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn delivery(number: u32) -> ServerId {
    let mut bytes = [0; 16];
    bytes[12..].copy_from_slice(&number.to_be_bytes());
    ServerId::from_bytes(bytes)
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn activate(store: &mut Store) -> LinkNumber {
    let new = NewLink {
        credentials: Credentials {
            account: AccountId::from_bytes([0xa1; 16]),
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    };
    store.activate(&new, at(0)).expect("linked")
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let link = activate(&mut store);
    (folder, store, link)
}

fn remember(store: &mut Store, link: LinkNumber, numbers: &[(u32, SystemTime)]) {
    for chunk in numbers.chunks(MAXIMUM_TRANSACTION_CHANGES / 4) {
        store
            .take_in(link, |change| {
                chunk
                    .iter()
                    .try_for_each(|&(number, at)| change.remember(delivery(number), at))
            })
            .expect("stored")
            .expect("remembered");
    }
}

fn is_known(store: &mut Store, link: LinkNumber, number: u32, now: SystemTime) -> bool {
    store
        .take_in(link, |change| change.is_duplicate(delivery(number), now))
        .expect("stored")
        .expect("read")
}

fn count(store: &Store, collection: Collection) -> usize {
    store
        .read(|transaction| transaction.count_records(collection))
        .expect("counted")
}

fn event(number: u32, text: &str) -> IncomingEvent {
    IncomingEvent {
        id: EventId::from_bytes([u8::try_from(number % 251).expect("small"); 16]),
        server_id: delivery(number),
        sender: ALEX,
        chat: ALEX.into(),
        approval: ApprovalId::from_bytes([3; 16]),
        assignment: None,
        sent_at: Some(at(1)),
        received_at: at(2),
        text: TextMessage::new(text.to_owned()).expect("a text"),
    }
}

#[test]
fn tells_apart_two_messages_that_share_a_sender_and_a_time() {
    let (_folder, mut store, link) = linked("same-time");
    remember(&mut store, link, &[(1, at(5))]);

    assert!(is_known(&mut store, link, 1, at(6)));
    assert!(!is_known(&mut store, link, 2, at(6)));
}

#[test]
fn knows_a_delivery_after_a_restart_and_forgets_it_with_its_link() {
    let (folder, mut store, link) = linked("restart");
    remember(&mut store, link, &[(1, at(5))]);
    drop(store);

    let mut store = open(&folder);
    assert!(is_known(&mut store, link, 1, at(6)));
    let next = activate(&mut store);

    assert!(!is_known(&mut store, next, 1, at(6)));
    assert_eq!(count(&store, Collection::DuplicateRecords), 0);
    assert_eq!(count(&store, Collection::DuplicateOrder), 0);
}

#[test]
fn keeps_no_content_in_what_it_remembers() {
    let (_folder, mut store, link) = linked("content-free");
    remember(&mut store, link, &[(7, at(5))]);

    let value = store
        .read(|transaction| {
            transaction.record(Collection::DuplicateRecords, &link.key(delivery(7).bytes()))
        })
        .expect("read")
        .expect("remembered");

    // Only when it arrived.
    assert_eq!(value.len(), 8);
}

#[test]
fn forgets_a_delivery_after_45_days() {
    let (_folder, mut store, link) = linked("age");
    remember(&mut store, link, &[(1, at(0))]);
    let just_before = at(0) + DUPLICATE_WINDOW - Duration::from_secs(1);

    assert!(is_known(&mut store, link, 1, just_before));
    assert!(!is_known(&mut store, link, 1, at(0) + DUPLICATE_WINDOW));
    // The next delivery clears it away.
    remember(&mut store, link, &[(2, at(0) + DUPLICATE_WINDOW)]);
    assert_eq!(count(&store, Collection::DuplicateRecords), 1);
    assert_eq!(count(&store, Collection::DuplicateOrder), 1);
}

#[test]
fn knows_a_delivery_still_once_the_clock_is_set_back() {
    let (_folder, mut store, link) = linked("set-back");
    remember(&mut store, link, &[(1, at(1_000))]);

    assert!(is_known(&mut store, link, 1, at(0)));
}

#[test]
fn does_not_forget_early_a_delivery_seen_again() {
    let (_folder, mut store, link) = linked("again");
    remember(&mut store, link, &[(1, at(0))]);
    let later = at(0) + DUPLICATE_WINDOW;
    remember(&mut store, link, &[(1, later)]);

    remember(&mut store, link, &[(2, later + Duration::from_secs(1))]);

    assert!(is_known(
        &mut store,
        link,
        1,
        later + Duration::from_secs(2)
    ));
    assert_eq!(count(&store, Collection::DuplicateOrder), 2);
}

#[test]
fn keeps_50000_deliveries_the_oldest_going_first_and_still_knows_a_waiting_one() {
    let (_folder, mut store, link) = linked("capacity");
    store
        .take_in(link, |change| {
            change.save_event(&event(0, "still waiting"))?;
            change.remember(delivery(0), at(0))
        })
        .expect("stored")
        .expect("saved");
    let limit = u32::try_from(Collection::DuplicateRecords.limit()).expect("a limit");
    let rest: Vec<_> = (1..limit)
        .map(|number| (number, at(u64::from(number) / 100 + 1)))
        .collect();
    remember(&mut store, link, &rest);
    assert_eq!(count(&store, Collection::DuplicateRecords), 50_000);

    remember(&mut store, link, &[(limit, at(1_000))]);

    assert_eq!(count(&store, Collection::DuplicateRecords), 50_000);
    assert_eq!(count(&store, Collection::DuplicateOrder), 50_000);
    let evicted: Option<Vec<u8>> = store
        .read(|transaction| {
            transaction.record(Collection::DuplicateRecords, &link.key(delivery(0).bytes()))
        })
        .expect("read");
    assert_eq!(evicted, None, "the oldest record went");
    assert!(
        is_known(&mut store, link, 0, at(1_001)),
        "its event still waits"
    );
    assert!(is_known(&mut store, link, limit, at(1_001)));
}

#[test]
fn keeps_nothing_when_remembering_fails_part_way() {
    let (_folder, mut store, link) = linked("rollback");

    let outcome = store.take_in(link, |change| {
        change.remember(delivery(1), at(0))?;
        Err::<(), StoreError>(StoreError::TooLarge)
    });

    assert_eq!(outcome, Ok(Err(StoreError::TooLarge)));
    assert!(!is_known(&mut store, link, 1, at(1)));
}

#[test]
fn keeps_discarded_deliveries_apart_and_no_more_than_their_limit() {
    let (_folder, mut store, link) = linked("discarded");
    remember(&mut store, link, &[(5_000, at(0))]);

    for number in 0..=1_000 {
        let arrived = at(u64::from(number) + 1);
        store
            .remember_discarded(link, delivery(number), arrived)
            .expect("remembered");
    }

    assert_eq!(count(&store, Collection::DiscardedDeliveries), 1_000);
    assert_eq!(count(&store, Collection::DiscardedOrder), 1_000);
    assert_eq!(count(&store, Collection::DuplicateRecords), 1);
    let now = at(2_000);
    assert_eq!(store.has_delivery(link, delivery(0), now), Ok(false));
    assert_eq!(store.has_delivery(link, delivery(1_000), now), Ok(true));
    assert_eq!(store.has_delivery(link, delivery(5_000), now), Ok(true));
}
