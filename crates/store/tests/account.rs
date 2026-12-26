mod support;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink, ProtocolRecord, RecordKind};
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber, RetirementSummary};
use sig_comm_core::send_state::{FailureReason, PartState, SendId, SendOutcome, SendResult};
use sig_comm_core::text_message::EventId;
use sig_comm_store::{Purpose, Store};
use support::{Folder, report, run_again};

const ACCOUNT_A: AccountId = AccountId::from_bytes([0xa1; 16]);
const ACCOUNT_B: AccountId = AccountId::from_bytes([0xb2; 16]);
const CONTACT: AccountId = AccountId::from_bytes([0xc3; 16]);
const LINKED_AT: SystemTime = SystemTime::UNIX_EPOCH;

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn new_link(account: AccountId, secret: &str) -> NewLink {
    let record = |kind, id| ProtocolRecord {
        kind,
        id,
        content: format!("{secret} {kind:?} {id}").into_bytes(),
    };
    NewLink {
        credentials: Credentials {
            account,
            device: DeviceId::new(2).expect("a device"),
            password: format!("password of {secret}"),
        },
        phone_identity: AccountId::from_bytes([0x0d; 16]),
        records: vec![
            record(RecordKind::AccountIdentity, 0),
            record(RecordKind::PhoneSignedPreKey, 7),
        ],
    }
}

fn number(value: u64) -> LinkNumber {
    LinkNumber::saved(value)
}

fn send(value: u8) -> SendId {
    SendId::from_bytes([value; 16])
}

fn put(store: &mut Store, collection: Collection, key: &[u8], value: &[u8]) {
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(collection, key, value)
        })
        .expect("saved");
}

fn has(store: &Store, collection: Collection, key: &[u8]) -> bool {
    store
        .read(|transaction| transaction.record(collection, key))
        .expect("read")
        .is_some()
}

fn count(store: &Store, collection: Collection) -> usize {
    store
        .read(|transaction| transaction.count_records(collection))
        .expect("counted")
}

fn put_part(store: &mut Store, link: LinkNumber, send: SendId, part: u16, state: PartState) {
    let key = link.key(&send.part_key(part));
    // The state, the record's version and the event ID, which is all that ending a send reads.
    let value = [&[state.code(), 1], event(send).bytes().as_slice(), b"x"].concat();
    put(store, Collection::OutgoingParts, &key, &value);
}

fn event(send: SendId) -> EventId {
    EventId::from_bytes(*send.bytes())
}

fn saved(send: SendId, result: SendResult) -> Vec<u8> {
    [event(send).bytes().as_slice(), &result.to_bytes()].concat()
}

fn result(store: &Store, send: SendId) -> Option<SendResult> {
    let (told_as, result) = store.send_result(send).expect("read")?;
    assert_eq!(told_as, event(send));
    Some(result)
}

/// One record of every kind that belongs to a link, and sends in every condition.
fn prepare_work(store: &mut Store, link: LinkNumber) {
    for collection in [
        Collection::IncomingMessages,
        Collection::PendingSenders,
        Collection::DuplicateRecords,
        Collection::AcknowledgedIds,
        Collection::Contacts,
    ] {
        put(store, collection, &link.key(b"one"), b"prepared");
    }
    put(store, Collection::Contacts, &link.key(b"two"), b"prepared");
    // Never attempted, partly accepted, under way, uncertain.
    put_part(store, link, send(1), 0, PartState::Waiting);
    put_part(store, link, send(2), 0, PartState::Accepted);
    put_part(store, link, send(2), 1, PartState::Waiting);
    put_part(store, link, send(3), 0, PartState::Accepted);
    put_part(store, link, send(3), 1, PartState::Attempting);
    put_part(store, link, send(4), 0, PartState::Uncertain);
    put_part(store, link, send(4), 1, PartState::Skipped);
}

#[test]
fn has_no_link_until_one_is_activated() {
    let folder = Folder::new("unlinked");
    let store = open(&folder);
    assert_eq!(store.link(), Ok(None));
    assert_eq!(store.retirement_summary(), Ok(None));
}

#[test]
fn keeps_an_activated_link_whole_across_restarts() {
    let folder = Folder::new("activate");
    let link = new_link(ACCOUNT_A, "first");
    assert_eq!(open(&folder).activate(&link, LINKED_AT), Ok(number(1)));

    let store = open(&folder);
    let saved = store.link().expect("read").expect("linked");
    assert_eq!(saved.number, number(1));
    assert_eq!(saved.credentials, link.credentials);
    assert_eq!(saved.phone_identity, link.phone_identity);
    assert!(!saved.is_removed);
    for record in &link.records {
        assert_eq!(
            store.protocol_record(number(1), record.kind, record.id),
            Ok(Some(record.content.clone()))
        );
    }
    assert_eq!(
        store.retirement_summary(),
        Ok(Some(RetirementSummary::default()))
    );
}

#[test]
fn activates_all_of_a_link_or_none_of_it() {
    let folder = Folder::new("all-or-none");
    let mut store = open(&folder);
    let mut link = new_link(ACCOUNT_A, "too large");
    link.records.push(ProtocolRecord {
        kind: RecordKind::AccountLastResortKey,
        id: 9,
        content: vec![1; MAXIMUM_STORED_VALUE_BYTES + 1],
    });
    assert!(store.activate(&link, LINKED_AT).is_err());
    drop(store);
    let store = open(&folder);
    assert_eq!(store.link(), Ok(None));
    assert_eq!(count(&store, Collection::ProtocolRecords), 0);
}

#[test]
fn counts_what_a_new_link_would_retire() {
    let folder = Folder::new("counts");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "first"), LINKED_AT)
        .expect("linked");
    prepare_work(&mut store, number(1));
    assert_eq!(
        store.retirement_summary(),
        Ok(Some(RetirementSummary {
            approvals: 2,
            waiting_events: 1,
            unfinished_sends: 4,
        }))
    );

    // A send that already has its result is finished.
    let finished = SendResult {
        outcome: SendOutcome::Sent,
        reason: None,
        confirmed_parts: 1,
        total_parts: 1,
        members: None,
    };
    put(
        &mut store,
        Collection::Results,
        send(1).bytes(),
        &saved(send(1), finished),
    );
    let summary = store.retirement_summary().expect("read").expect("linked");
    assert_eq!(summary.unfinished_sends, 3);
}

#[test]
fn gives_every_unfinished_send_its_result_and_retires_the_rest() {
    let folder = Folder::new("retire");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "first"), LINKED_AT)
        .expect("linked");
    prepare_work(&mut store, number(1));
    put(
        &mut store,
        Collection::ClientIds,
        b"app chose this",
        b"kept",
    );
    let earlier = SendResult {
        outcome: SendOutcome::Sent,
        reason: None,
        confirmed_parts: 1,
        total_parts: 1,
        members: None,
    };
    put(
        &mut store,
        Collection::Results,
        send(9).bytes(),
        &saved(send(9), earlier),
    );

    assert_eq!(
        store.activate(&new_link(ACCOUNT_B, "second"), LINKED_AT),
        Ok(number(2))
    );

    for collection in [
        Collection::IncomingMessages,
        Collection::OutgoingParts,
        Collection::PendingSenders,
        Collection::DuplicateRecords,
        Collection::AcknowledgedIds,
        Collection::Contacts,
    ] {
        assert_eq!(count(&store, collection), 0, "{collection:?}");
    }
    let relinked = (SendOutcome::Failed, FailureReason::Relinked);
    let in_doubt = (SendOutcome::Unknown, FailureReason::Uncertain);
    let outcomes = [
        (1, relinked, 0, 1),
        (2, relinked, 1, 2),
        (3, in_doubt, 1, 2),
        (4, in_doubt, 0, 2),
    ];
    for (id, (outcome, reason), confirmed_parts, total_parts) in outcomes {
        let expected = SendResult {
            outcome,
            reason: Some(reason),
            confirmed_parts,
            total_parts,
            members: None,
        };
        assert_eq!(result(&store, send(id)), Some(expected), "send {id}");
    }
    assert_eq!(result(&store, send(9)), Some(earlier));
    assert!(has(&store, Collection::ClientIds, b"app chose this"));
    assert_eq!(count(&store, Collection::ProtocolRecords), 2);
    assert_eq!(
        store.protocol_record(number(1), RecordKind::AccountIdentity, 0),
        Ok(None)
    );
}

#[test]
fn leaves_nothing_of_the_old_keys_or_password_in_the_files() {
    let folder = Folder::new("erased");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "OLD-SECRET-MARKER"), LINKED_AT)
        .expect("linked");
    store
        .activate(&new_link(ACCOUNT_B, "fresh"), LINKED_AT)
        .expect("linked again");
    for (name, content) in folder.contents() {
        assert!(
            !content
                .windows(b"OLD-SECRET-MARKER".len())
                .any(|window| window == b"OLD-SECRET-MARKER"),
            "{name} still holds it"
        );
    }
}

/// The suspension lives under our account and the contact, so only that account meets it again.
#[test]
fn keeps_suspensions_for_the_account_they_belong_to() {
    let folder = Folder::new("suspensions");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "a"), LINKED_AT)
        .expect("linked");
    put(
        &mut store,
        Collection::Suspensions,
        &Store::suspension_key(ACCOUNT_A, CONTACT),
        b"unverified",
    );
    let is_suspended = |store: &Store| {
        let ours = store.link().expect("read").expect("linked").credentials;
        store.is_suspended(ours.account, CONTACT).expect("read")
    };
    assert!(is_suspended(&store));

    store
        .activate(&new_link(ACCOUNT_B, "b"), LINKED_AT)
        .expect("linked");
    drop(store);
    let mut store = open(&folder);
    assert!(!is_suspended(&store));

    store
        .activate(&new_link(ACCOUNT_A, "a again"), LINKED_AT)
        .expect("linked");
    assert!(is_suspended(&store));
    assert_eq!(count(&store, Collection::Suspensions), 1);
}

#[test]
fn marks_the_current_link_removed_and_no_other() {
    let folder = Folder::new("removed");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "a"), LINKED_AT)
        .expect("linked");
    store
        .activate(&new_link(ACCOUNT_A, "a again"), LINKED_AT)
        .expect("linked");

    // A late report about the earlier link changes nothing.
    store.mark_removed(number(1)).expect("ignored");
    assert!(!store.link().expect("read").expect("linked").is_removed);
    store.mark_removed(number(2)).expect("marked");
    drop(store);
    let mut store = open(&folder);
    assert!(store.link().expect("read").expect("linked").is_removed);

    store
        .activate(&new_link(ACCOUNT_A, "back"), LINKED_AT)
        .expect("linked");
    assert!(!store.link().expect("read").expect("linked").is_removed);
}

/// More than one change can hold, by number and by size.
#[test]
fn retires_more_than_one_change_can_hold() {
    let folder = Folder::new("large");
    let mut store = open(&folder);
    store
        .activate(&new_link(ACCOUNT_A, "a"), LINKED_AT)
        .expect("linked");
    let large = vec![3; MAXIMUM_STORED_VALUE_BYTES];
    for index in 0..10_u32 {
        let key = number(1).key(&index.to_be_bytes());
        put(&mut store, Collection::IncomingMessages, &key, &large);
    }
    for index in 0..250_u32 {
        let key = number(1).key(&index.to_be_bytes());
        put(&mut store, Collection::Contacts, &key, b"contact");
    }
    for part in 0..150_u16 {
        put_part(&mut store, number(1), send(5), part, PartState::Waiting);
    }
    store
        .activate(&new_link(ACCOUNT_B, "b"), LINKED_AT)
        .expect("linked");
    assert_eq!(count(&store, Collection::IncomingMessages), 0);
    assert_eq!(count(&store, Collection::Contacts), 0);
    assert_eq!(count(&store, Collection::OutgoingParts), 0);
    let expected = SendResult {
        outcome: SendOutcome::Failed,
        reason: Some(FailureReason::Relinked),
        confirmed_parts: 0,
        total_parts: 150,
        members: None,
    };
    assert_eq!(result(&store, send(5)), Some(expected));
}

const STOP_FOLDER: &str = "SIG_COMM_RELINK_FOLDER";

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_relinks_until_stopped() {
    let Some(path) = std::env::var_os(STOP_FOLDER) else {
        return;
    };
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    report("relinking");
    let _kept = store.activate(&new_link(ACCOUNT_B, "second"), LINKED_AT);
    report("relinked");
}

fn stop_during_a_relink(folder: &Path, delay: Duration) {
    let mut child = run_again("child_relinks_until_stopped")
        .env(STOP_FOLDER, folder)
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts");
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let started = lines
        .by_ref()
        .any(|line| line.expect("readable") == "relinking");
    assert!(started, "the child ended early");
    thread::sleep(delay);
    child.kill().expect("stopped");
    child.wait().expect("ended");
}

/// Stopped before the commit, the old link and its work stay. Stopped after it, the next start
/// finishes the retirement.
#[test]
fn a_stopped_relink_leaves_the_old_link_or_the_new_one_whole() {
    let mut old_links = 0;
    let mut new_links = 0;
    for stop in 0..120_u64 {
        let folder = Folder::new("relink-stop");
        {
            let mut store = open(&folder);
            store
                .activate(&new_link(ACCOUNT_A, "first"), LINKED_AT)
                .expect("linked");
            prepare_work(&mut store, number(1));
        }
        stop_during_a_relink(folder.path(), Duration::from_micros(stop * stop % 40_000));

        let mut store = open(&folder);
        store.retire_earlier_links().expect("retired");
        let saved = store.link().expect("read").expect("linked");
        if saved.number == number(1) {
            old_links += 1;
            assert_eq!(saved.credentials.account, ACCOUNT_A);
            assert_eq!(count(&store, Collection::Contacts), 2, "stop {stop}");
            assert_eq!(count(&store, Collection::OutgoingParts), 7);
            assert_eq!(result(&store, send(3)), None);
        } else {
            new_links += 1;
            assert_eq!(saved.credentials.account, ACCOUNT_B);
            assert_eq!(count(&store, Collection::Contacts), 0, "stop {stop}");
            assert_eq!(count(&store, Collection::OutgoingParts), 0);
            assert_eq!(count(&store, Collection::ProtocolRecords), 2);
            for id in 1..=4 {
                assert!(result(&store, send(id)).is_some(), "stop {stop}, send {id}");
            }
        }
    }
    assert!(
        old_links > 0 && new_links > 0,
        "the stops missed one side: {old_links} old, {new_links} new"
    );
}

#[test]
fn keeps_when_the_link_was_made() {
    let folder = Folder::new("linked-at");
    let made = SystemTime::UNIX_EPOCH + Duration::from_millis(1_800_000_000_123);
    open(&folder)
        .activate(&new_link(ACCOUNT_A, "first"), made)
        .expect("linked");

    let link = open(&folder).link().expect("read").expect("linked");
    assert_eq!(link.linked_at, made);
}
