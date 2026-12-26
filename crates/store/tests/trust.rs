mod support;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{Purpose, Store, StoreError};
use support::{Folder, fill_to_the_last_page, report, run_again};

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);

fn account(number: u16) -> AccountId {
    let mut bytes = [0xc0; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    AccountId::from_bytes(bytes)
}

fn identity(value: u8) -> Identity {
    Identity::from_bytes(&[value; 33]).expect("an identity")
}

fn contact(number: u16, alias: &str) -> Contact {
    Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account: account(number),
        name: Name::parse(alias).expect("a name"),
        identity: identity(1),
    }
}

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn link(store: &mut Store) -> LinkNumber {
    let new = NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "secret".to_owned(),
        },
        phone_identity: OURS,
        records: Vec::new(),
    };
    store
        .activate(&new, SystemTime::UNIX_EPOCH)
        .expect("linked")
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let number = link(&mut store);
    (folder, store, number)
}

fn waiting(store: &Store, link: LinkNumber) -> Vec<(AccountId, u64)> {
    let mut entries: Vec<_> = store
        .pending_senders(link)
        .expect("read")
        .into_iter()
        .map(|entry| (entry.account, entry.count))
        .collect();
    entries.sort_by_key(|(account, _)| *account.bytes());
    entries
}

#[test]
fn counts_a_waiting_sender_and_keeps_when_they_last_wrote() {
    let (folder, mut store, link) = linked("waiting");
    store.note_pending(link, account(1), at(10)).expect("noted");
    store.note_pending(link, account(2), at(11)).expect("noted");
    store.note_pending(link, account(1), at(12)).expect("noted");
    drop(store);

    let store = open(&folder);
    assert_eq!(waiting(&store, link), [(account(1), 2), (account(2), 1)]);
    let seen = store.pending_senders(link).expect("read");
    let first = seen
        .iter()
        .find(|entry| entry.account == account(1))
        .expect("there");
    assert_eq!(first.last_seen, at(12));
}

#[test]
fn keeps_100_waiting_senders_and_drops_the_least_recently_seen() {
    let (_folder, mut store, link) = linked("hundred");
    for number in 0..100 {
        store
            .note_pending(link, account(number), at(u64::from(number)))
            .expect("noted");
    }
    // Writing again makes the oldest entry the newest one.
    store
        .note_pending(link, account(0), at(200))
        .expect("noted");
    store
        .note_pending(link, account(100), at(201))
        .expect("noted");

    let kept: Vec<_> = waiting(&store, link)
        .into_iter()
        .map(|(account, _)| account)
        .collect();
    assert_eq!(kept.len(), 100);
    assert!(kept.contains(&account(0)) && kept.contains(&account(100)));
    assert!(!kept.contains(&account(1)));
}

#[test]
fn approves_a_contact_and_takes_them_off_the_waiting_list_at_once() {
    let (folder, mut store, link) = linked("approve");
    store.note_pending(link, account(1), at(1)).expect("noted");
    store.note_pending(link, account(2), at(2)).expect("noted");

    store.approve(link, &contact(1, "alex")).expect("approved");
    drop(store);

    let store = open(&folder);
    assert_eq!(store.contacts(link), Ok(vec![contact(1, "alex")]));
    assert_eq!(
        store.contact(link, account(1)),
        Ok(Some(contact(1, "alex")))
    );
    assert_eq!(store.contact(link, account(2)), Ok(None));
    assert_eq!(waiting(&store, link), [(account(2), 1)]);
}

#[test]
fn removes_only_the_contact_and_keeps_their_suspension() {
    let (_folder, mut store, link) = linked("remove");
    store.approve(link, &contact(1, "alex")).expect("approved");
    store.approve(link, &contact(2, "sam")).expect("approved");
    store
        .suspend(link, OURS, account(1), identity(9), at(2))
        .expect("saved");

    store
        .remove_contact(link, OURS, account(1), at(2))
        .expect("removed");

    assert_eq!(store.contacts(link), Ok(vec![contact(2, "sam")]));
    assert_eq!(store.suspension(OURS, account(1)), Ok(Some(identity(9))));
}

#[test]
fn ends_a_suspension_only_together_with_the_new_identity() {
    let (folder, mut store, link) = linked("verify");
    store.approve(link, &contact(1, "alex")).expect("approved");
    store
        .suspend(link, OURS, account(1), identity(9), at(2))
        .expect("saved");

    let verified = Contact {
        identity: identity(9),
        ..contact(1, "alex")
    };
    store
        .verify(link, OURS, &verified, at(3))
        .expect("verified");
    drop(store);

    let store = open(&folder);
    assert_eq!(store.contacts(link), Ok(vec![verified]));
    assert_eq!(store.suspension(OURS, account(1)), Ok(None));
}

#[test]
fn keeps_suspensions_but_no_contacts_across_a_new_link() {
    let (_folder, mut store, first) = linked("relink");
    store.approve(first, &contact(1, "alex")).expect("approved");
    store.note_pending(first, account(2), at(1)).expect("noted");
    store
        .suspend(first, OURS, account(1), identity(9), at(2))
        .expect("saved");

    let second = link(&mut store);

    assert_eq!(store.contacts(second), Ok(Vec::new()));
    assert_eq!(store.contacts(first), Ok(Vec::new()));
    assert_eq!(store.pending_senders(second), Ok(Vec::new()));
    assert_eq!(store.suspension(OURS, account(1)), Ok(Some(identity(9))));
}

#[test]
fn saves_a_denial_when_new_work_no_longer_fits_and_says_when_it_cannot() {
    let (_folder, mut store, link) = linked("full");
    fill_to_the_last_page(&mut store);
    assert_eq!(
        store.approve(link, &contact(1, "alex")),
        Err(StoreError::Full)
    );
    assert_eq!(
        store.note_pending(link, account(2), at(1)),
        Err(StoreError::Full)
    );
    store
        .suspend(link, OURS, account(1), identity(9), at(2))
        .expect("saved");

    for first in (0..1_000_u16).step_by(100) {
        store
            .write(Purpose::Completion, |transaction| {
                for number in first..first + 100 {
                    let key = Store::suspension_key(OURS, account(number.saturating_add(2)));
                    let full = transaction.put_record(Collection::Suspensions, &key, &[9; 33]);
                    if full == Err(StoreError::LimitReached(Collection::Suspensions)) {
                        break;
                    }
                    full?;
                }
                Ok(())
            })
            .expect("filled");
    }

    assert_eq!(
        store.suspend(link, OURS, account(5_000), identity(8), at(3)),
        Err(StoreError::LimitReached(Collection::Suspensions))
    );
    // Saying again what is already saved needs no room.
    store
        .suspend(link, OURS, account(1), identity(7), at(4))
        .expect("saved");
}

#[test]
fn does_not_guess_at_records_it_cannot_read() {
    let (_folder, mut store, link) = linked("damaged");
    store
        .write(Purpose::NewWork, |transaction| {
            transaction.put_record(Collection::Contacts, &link.key(account(1).bytes()), b"?")?;
            transaction.put_record(
                Collection::PendingSenders,
                &link.key(account(2).bytes()),
                b"?",
            )?;
            let key = Store::suspension_key(OURS, account(3));
            transaction.put_record(Collection::Suspensions, &key, b"?")
        })
        .expect("saved");

    assert_eq!(store.contacts(link), Err(StoreError::Unavailable));
    assert_eq!(
        store.contact(link, account(1)),
        Err(StoreError::Unavailable)
    );
    assert_eq!(store.pending_senders(link), Err(StoreError::Unavailable));
    assert_eq!(
        store.suspension(OURS, account(3)),
        Err(StoreError::Unavailable)
    );
    assert_eq!(store.is_suspended(OURS, account(3)), Ok(true));
}

const STOP_FOLDER: &str = "SIG_COMM_APPROVAL_FOLDER";

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_approves_until_stopped() {
    let Some(path) = std::env::var_os(STOP_FOLDER) else {
        return;
    };
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let link = store.link().expect("read").expect("linked").number;
    report("approving");
    let _kept = store.approve(link, &contact(1, "alex"));
    report("approved");
}

fn stop_during_an_approval(folder: &Path, delay: Duration) {
    let mut child = run_again("child_approves_until_stopped")
        .env(STOP_FOLDER, folder)
        .stdout(Stdio::piped())
        .spawn()
        .expect("the child starts");
    let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
    let started = lines
        .by_ref()
        .any(|line| line.expect("readable") == "approving");
    assert!(started, "the child ended early");
    thread::sleep(delay);
    child.kill().expect("stopped");
    child.wait().expect("ended");
}

#[test]
fn a_stopped_approval_is_complete_or_absent() {
    let mut absent = 0;
    let mut complete = 0;
    for stop in 0..80_u64 {
        let (folder, mut store, link) = linked("approve-stop");
        store.note_pending(link, account(1), at(1)).expect("noted");
        drop(store);
        stop_during_an_approval(folder.path(), Duration::from_micros(stop * stop % 30_000));

        let store = open(&folder);
        let contacts = store.contacts(link).expect("read");
        if contacts.is_empty() {
            absent += 1;
            assert_eq!(waiting(&store, link), [(account(1), 1)], "stop {stop}");
        } else {
            complete += 1;
            assert_eq!(contacts, [contact(1, "alex")], "stop {stop}");
            assert_eq!(waiting(&store, link), [], "stop {stop}");
        }
    }
    assert!(
        absent > 0 && complete > 0,
        "the stops missed one side: {absent} absent, {complete} complete"
    );
}
