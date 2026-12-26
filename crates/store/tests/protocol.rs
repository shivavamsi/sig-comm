mod support;

use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink, ProtocolRecord, RecordKind};
use sig_comm_core::key_supply::{KeyNumbers, UpkeepProgress};
use sig_comm_core::limits::{DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::{
    KeyKind, OurIdentity, PeerDevice, ProtocolRecords, RecordKey,
};
use sig_comm_core::repair::RepairHistory;
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{Store, StoreError};
use support::Folder;

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0xc1; 16]);
const SAM: AccountId = AccountId::from_bytes([0xc2; 16]);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn device(number: u8) -> DeviceId {
    DeviceId::new(number).expect("a device")
}

fn session(identity: OurIdentity, account: AccountId, number: u8) -> RecordKey {
    RecordKey::Session(
        identity,
        PeerDevice {
            account,
            device: device(number),
        },
    )
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn new_link(records: Vec<ProtocolRecord>) -> NewLink {
    NewLink {
        credentials: Credentials {
            account: OURS,
            device: device(2),
            password: "secret".to_owned(),
        },
        phone_identity: OURS,
        records,
    }
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let link = store
        .activate(&new_link(Vec::new()), SystemTime::UNIX_EPOCH)
        .expect("linked");
    (folder, store, link)
}

fn save(store: &mut Store, link: LinkNumber, keys: &[(RecordKey, &str)]) {
    store
        .attempt(link, |records| {
            for (key, content) in keys {
                records.save(*key, content.as_bytes())?;
            }
            Ok::<_, sig_comm_core::protocol_records::RecordsFailure>(())
        })
        .expect("stored")
        .expect("saved");
}

fn read(store: &mut Store, link: LinkNumber, key: RecordKey) -> Option<Vec<u8>> {
    store
        .attempt(link, |records| records.record(key))
        .expect("stored")
        .expect("read")
}

#[test]
fn keeps_what_a_successful_step_saved_and_each_kind_apart() {
    let (folder, mut store, link) = linked("kept");
    let keys = [
        (RecordKey::Identity(OurIdentity::Account), "identity"),
        (
            RecordKey::RegistrationId(OurIdentity::Account),
            "registration",
        ),
        (
            RecordKey::Key(OurIdentity::Account, KeyKind::OneTime, 0),
            "one-time",
        ),
        (
            RecordKey::Key(OurIdentity::Account, KeyKind::Signed, 0),
            "signed",
        ),
        (
            RecordKey::Key(OurIdentity::Account, KeyKind::OneTimePostQuantum, 0),
            "one-time-pq",
        ),
        (
            RecordKey::Key(OurIdentity::Account, KeyKind::LastResort, 0),
            "last-resort",
        ),
        (
            RecordKey::Key(OurIdentity::Phone, KeyKind::OneTime, 0),
            "phone one-time",
        ),
        (session(OurIdentity::Account, ALEX, 1), "session"),
        (session(OurIdentity::Phone, ALEX, 1), "phone session"),
        (RecordKey::Identity(OurIdentity::Phone), "phone identity"),
        (
            RecordKey::RegistrationId(OurIdentity::Phone),
            "phone registration",
        ),
        (
            RecordKey::Key(OurIdentity::Phone, KeyKind::Signed, 0),
            "phone signed",
        ),
        (
            RecordKey::Key(OurIdentity::Phone, KeyKind::OneTimePostQuantum, 0),
            "phone one-time-pq",
        ),
        (
            RecordKey::Key(OurIdentity::Phone, KeyKind::LastResort, 0),
            "phone last-resort",
        ),
        (RecordKey::SeenBaseKeys(OurIdentity::Account, 0), "seen"),
        (RecordKey::SeenBaseKeys(OurIdentity::Phone, 0), "phone seen"),
    ];
    save(&mut store, link, &keys);
    drop(store);

    let mut store = open(&folder);

    for (key, content) in keys {
        assert_eq!(
            read(&mut store, link, key),
            Some(content.into()),
            "{content}"
        );
    }
}

#[test]
fn finds_the_records_of_a_completed_link() {
    let folder = Folder::new("linked-records");
    let mut store = open(&folder);
    let records = vec![
        ProtocolRecord {
            kind: RecordKind::PhoneSignedPreKey,
            id: 7,
            content: b"made at linking".to_vec(),
        },
        ProtocolRecord {
            kind: RecordKind::AccountIdentity,
            id: 0,
            content: b"ours".to_vec(),
        },
    ];
    let link = store
        .activate(&new_link(records), SystemTime::UNIX_EPOCH)
        .expect("linked");

    let signed = RecordKey::Key(OurIdentity::Phone, KeyKind::Signed, 7);
    assert_eq!(
        read(&mut store, link, signed),
        Some(b"made at linking".to_vec())
    );
    let identity = RecordKey::Identity(OurIdentity::Account);
    assert_eq!(read(&mut store, link, identity), Some(b"ours".to_vec()));
}

#[test]
fn keeps_nothing_of_a_step_that_fails() {
    let (_folder, mut store, link) = linked("failed-step");
    let kept = session(OurIdentity::Account, ALEX, 1);
    save(&mut store, link, &[(kept, "before")]);

    let outcome = store.attempt(link, |records| {
        records.save(kept, b"after").expect("saved");
        records
            .remove(RecordKey::Identity(OurIdentity::Account))
            .expect("removed");
        records
            .save(session(OurIdentity::Account, SAM, 1), b"new")
            .expect("saved");
        Err::<(), _>("refused")
    });

    assert_eq!(outcome, Ok(Err("refused")));
    assert_eq!(read(&mut store, link, kept), Some(b"before".to_vec()));
    assert_eq!(
        read(&mut store, link, session(OurIdentity::Account, SAM, 1)),
        None
    );
    save(&mut store, link, &[(kept, "the store still works")]);
}

#[test]
fn keeps_nothing_when_one_record_cannot_be_written_whatever_the_step_says() {
    let (_folder, mut store, link) = linked("failed-write");
    let first = session(OurIdentity::Account, ALEX, 1);

    let outcome = store.attempt(link, |records| {
        records.save(first, b"small").expect("saved");
        let oversized = vec![0; MAXIMUM_STORED_VALUE_BYTES + 1];
        let _ignored = records.save(session(OurIdentity::Account, ALEX, 2), &oversized);
        Ok::<_, &str>("carried on")
    });

    assert_eq!(outcome, Err(StoreError::TooLarge));
    assert_eq!(read(&mut store, link, first), None);
}

#[test]
fn lists_the_keys_of_one_kind_and_the_devices_of_one_account() {
    let (_folder, mut store, link) = linked("lists");
    let one_time = |identity, number| RecordKey::Key(identity, KeyKind::OneTime, number);
    save(
        &mut store,
        link,
        &[
            (one_time(OurIdentity::Account, 5), "a"),
            (one_time(OurIdentity::Account, 0x00FF_FFFF), "b"),
            (one_time(OurIdentity::Phone, 6), "c"),
            (
                RecordKey::Key(OurIdentity::Account, KeyKind::Signed, 7),
                "d",
            ),
            (session(OurIdentity::Account, ALEX, 1), "e"),
            (session(OurIdentity::Account, ALEX, 3), "f"),
            (session(OurIdentity::Account, SAM, 2), "g"),
            (session(OurIdentity::Phone, ALEX, 4), "h"),
        ],
    );

    let (numbers, devices) = store
        .attempt(link, |records| {
            Ok::<_, sig_comm_core::protocol_records::RecordsFailure>((
                records.key_numbers(OurIdentity::Account, KeyKind::OneTime)?,
                records.session_devices(OurIdentity::Account, ALEX)?,
            ))
        })
        .expect("stored")
        .expect("listed");

    assert_eq!(numbers, [5, 0x00FF_FFFF]);
    assert_eq!(devices, [device(1), device(3)]);
}

#[test]
fn keeps_how_far_upkeep_has_come_and_what_was_repaired() {
    let (folder, mut store, link) = linked("progress");
    let progress = UpkeepProgress {
        last_done: at(10),
        signed_made: at(20),
        pending: Some(KeyNumbers {
            one_time: vec![1, 2, 3],
            one_time_post_quantum: Vec::new(),
            signed: None,
            last_resort: Some(9),
        }),
        last_one_time: 3,
        last_post_quantum: 9,
        last_signed: 0x00FF_FFFF,
    };
    let history = RepairHistory::of(vec![(device(1), at(30)), (device(127), at(40))]);
    assert_eq!(store.upkeep(link, OurIdentity::Account), Ok(None));
    store
        .attempt(link, |records| {
            records.save_upkeep(OurIdentity::Account, &progress)?;
            records.save_repair_history(ALEX, &history)
        })
        .expect("stored")
        .expect("saved");
    drop(store);

    let mut store = open(&folder);

    assert_eq!(store.upkeep(link, OurIdentity::Account), Ok(Some(progress)));
    assert_eq!(store.upkeep(link, OurIdentity::Phone), Ok(None));
    let (kept, none) = store
        .attempt(link, |records| {
            Ok::<_, StoreError>((records.repair_history(ALEX)?, records.repair_history(SAM)?))
        })
        .expect("stored")
        .expect("read");
    assert_eq!(kept, history);
    assert_eq!(none, RepairHistory::default());
}

fn contact(account: AccountId) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account,
        name: Name::parse(if account == ALEX { "alex" } else { "sam" }).expect("a name"),
        identity: Identity::from_bytes(&[1; 33]).expect("an identity"),
    }
}

#[test]
fn forgets_the_sessions_of_a_contact_who_is_removed_or_verified_anew() {
    let (_folder, mut store, link) = linked("forgotten");
    for account in [ALEX, SAM] {
        store.approve(link, &contact(account)).expect("approved");
    }
    let alex = [
        session(OurIdentity::Account, ALEX, 1),
        session(OurIdentity::Phone, ALEX, 2),
    ];
    let sam = session(OurIdentity::Account, SAM, 1);
    save(
        &mut store,
        link,
        &[(alex[0], "a"), (alex[1], "b"), (sam, "c")],
    );

    store
        .remove_contact(link, OURS, ALEX, at(5))
        .expect("removed");

    assert_eq!(read(&mut store, link, alex[0]), None);
    assert_eq!(read(&mut store, link, alex[1]), None);
    assert_eq!(read(&mut store, link, sam), Some(b"c".to_vec()));
    store
        .verify(link, OURS, &contact(SAM), at(6))
        .expect("verified");
    assert_eq!(read(&mut store, link, sam), None);
}

#[test]
fn retires_the_records_of_an_earlier_link() {
    let (_folder, mut store, link) = linked("retired");
    let kept = session(OurIdentity::Account, ALEX, 1);
    save(&mut store, link, &[(kept, "old")]);

    let next = store
        .activate(&new_link(Vec::new()), SystemTime::UNIX_EPOCH)
        .expect("linked again");

    assert_eq!(read(&mut store, link, kept), None);
    assert_eq!(read(&mut store, next, kept), None);
}
