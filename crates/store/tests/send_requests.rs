//! What apps asked to have sent: kept with the send under the app's client ID, and gone from there
//! but for the ID once the result is the app's to take over.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::{BufRead, BufReader};
use std::process::Stdio;
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::client_request::{ClientId, Kept, ScopeId, TextFormat};
use sig_comm_core::formatting::Part;
use sig_comm_core::limits::{CLIENT_ID_WINDOW, Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::name::Name;
use sig_comm_core::send_request::Asked;
use sig_comm_core::send_state::{Quoted, SendId, SendOutcome, SendResult};
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_core::trust::{ApprovalId, Contact, Identity};
use sig_comm_store::{
    AppResult, AppSend, NewSend, Owed, Owner, PartOutcome, Purpose, SendHold, Store, StoreError,
};
use support::{Folder, fill_to_the_last_page, report, run_again};

const OURS: AccountId = AccountId::from_bytes([0xa1; 16]);
const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const AGENTS_CHAT: AssignmentId = AssignmentId::from_bytes([3; 16]);
const A_MILLISECOND: Duration = Duration::from_millis(1);

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn scope(text: &str) -> ScopeId {
    ScopeId::parse(text).expect("a scope")
}

fn agent() -> ScopeId {
    scope("agent-scope")
}

fn bot() -> ScopeId {
    scope("bot-scope")
}

fn client(text: &str) -> ClientId {
    ClientId::parse(text).expect("a client ID")
}

fn open(folder: &Folder) -> Store {
    Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens")
}

fn activate(store: &mut Store) -> LinkNumber {
    let new = NewLink {
        credentials: Credentials {
            account: OURS,
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: OURS,
        records: Vec::new(),
    };
    store.activate(&new, at(0)).expect("linked")
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = open(&folder);
    let link = activate(&mut store);
    let alex = Contact {
        approval: ApprovalId::from_bytes([3; 16]),
        account: ALEX,
        name: Name::parse("alex").expect("a name"),
        identity: Identity::from_bytes(&[1; 33]).expect("an identity"),
    };
    store.approve(link, &alex).expect("approved");
    (folder, store, link)
}

fn send_id(number: u16) -> SendId {
    let mut bytes = [0x5e; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    SendId::from_bytes(bytes)
}

fn event_of(number: u16) -> EventId {
    let mut bytes = [0xe7; 16];
    bytes[14..].copy_from_slice(&number.to_be_bytes());
    EventId::from_bytes(bytes)
}

fn asked(text: &str) -> Asked {
    Asked {
        chat: Name::parse("alex").expect("a name"),
        text: text.to_owned(),
        format: TextFormat::Plain,
        quote_id: None,
        lifetime: Duration::from_hours(1),
    }
}

/// Accepts a text of the app of `scope` for Alex's chat.
fn accept_with(
    store: &mut Store,
    link: LinkNumber,
    scope: &ScopeId,
    client_id: &str,
    number: u16,
    quoted: Option<Quoted>,
    now: SystemTime,
) -> Result<(), StoreError> {
    let texts = [Part::plain(
        TextMessage::new("hello".to_owned()).expect("a text"),
    )];
    let request = AppSend {
        scope,
        client_id: &client(client_id),
        asked: &asked("hello"),
        quoted,
        assignment: AGENTS_CHAT,
        send: NewSend {
            id: send_id(number),
            event: event_of(number),
            approval: ApprovalId::from_bytes([3; 16]),
            chat: ALEX.into(),
            expires: at(1_000_000),
            parts: &texts,
            members: &[],
        },
    };
    store.accept_app_send(link, &request, &[agent(), bot()], now, true)
}

fn accept(
    store: &mut Store,
    link: LinkNumber,
    scope: &ScopeId,
    client_id: &str,
    number: u16,
    now: SystemTime,
) -> Result<(), StoreError> {
    accept_with(store, link, scope, client_id, number, None, now)
}

fn kept(store: &Store, link: LinkNumber, scope: &ScopeId, client_id: &str) -> Option<Kept> {
    store
        .client_request(link, scope, &client(client_id))
        .expect("read")
}

/// Hands the one part of a send over and records that Signal accepted it.
fn send_it(store: &mut Store, link: LinkNumber, number: u16) {
    for is_handed_over in [false, true] {
        let done = store.attempt(link, |change| {
            if is_handed_over {
                change.settle(send_id(number), 0, PartOutcome::Accepted)
            } else {
                change.hand_over(send_id(number), 0)
            }
        });
        assert!(matches!(done, Ok(Ok(true))), "{done:?}");
    }
}

/// The results that wait for the app of `scope`.
fn results_owed(store: &Store, link: LinkNumber, scope: &ScopeId) -> Vec<AppResult> {
    let owner = Owner {
        scope,
        assignments: &[AGENTS_CHAT],
        chat: None,
    };
    let owed = store.owed(link, &owner).expect("read");
    owed.into_iter()
        .filter_map(|event| match store.owed_item(link, &owner, event) {
            Ok(Some(Owed::Result(result))) => Some(result),
            _ => None,
        })
        .collect()
}

fn count(store: &Store, collection: Collection) -> usize {
    store
        .read(|transaction| transaction.count_records(collection))
        .expect("read")
}

#[test]
fn keeps_what_was_asked_until_the_send_has_its_result_and_then_only_the_id() {
    let (_folder, mut store, link) = linked("asked");

    accept(&mut store, link, &agent(), "reply-1", 1, at(10)).expect("accepted");

    let unfinished = Kept::Unfinished {
        send: send_id(1),
        asked: asked("hello"),
    };
    assert_eq!(kept(&store, link, &agent(), "reply-1"), Some(unfinished));
    assert_eq!(kept(&store, link, &bot(), "reply-1"), None);
    assert_eq!(store.app_sends(link), Ok(vec![(send_id(1), agent())]));
    assert_eq!(store.unfinished_parts(link).expect("read").len(), 1);
    assert_eq!(store.conclude_app_sends(link, at(15), &[]), Ok(false));

    send_it(&mut store, link, 1);
    assert_eq!(store.conclude_app_sends(link, at(20), &[]), Ok(true));

    let ended = Kept::Ended {
        send: send_id(1),
        at: at(20),
    };
    assert_eq!(kept(&store, link, &agent(), "reply-1"), Some(ended));
    assert_eq!(store.app_sends(link), Ok(Vec::new()));
    let result = AppResult {
        event: event_of(1),
        send: send_id(1),
        scope: agent(),
        chat: ALEX.into(),
        client_id: client("reply-1"),
        result: SendResult {
            outcome: SendOutcome::Sent,
            reason: None,
            confirmed_parts: 1,
            total_parts: 1,
            members: None,
        },
    };
    assert_eq!(results_owed(&store, link, &agent()), [result]);
    // Looking again makes no second result.
    assert_eq!(store.conclude_app_sends(link, at(30), &[]), Ok(false));
    assert_eq!(results_owed(&store, link, &agent()).len(), 1);
}

#[test]
fn keeps_nothing_of_a_send_that_has_no_room_for_its_parts() {
    let (_folder, mut store, link) = linked("full");
    let texts = vec![Part::plain(TextMessage::new("x".to_owned()).expect("a text")); 5];
    for number in 0..100 {
        let send = NewSend {
            id: send_id(number),
            event: event_of(number),
            approval: ApprovalId::from_bytes([3; 16]),
            chat: ALEX.into(),
            expires: at(1_000),
            parts: &texts,
            members: &[],
        };
        store.queue_send(link, &send, at(10)).expect("queued");
    }

    let refused = accept(&mut store, link, &agent(), "reply-1", 200, at(10));

    assert_eq!(
        refused,
        Err(StoreError::LimitReached(Collection::OutgoingParts))
    );
    assert_eq!(kept(&store, link, &agent(), "reply-1"), None);
    assert_eq!(store.app_sends(link), Ok(Vec::new()));
}

#[test]
fn lets_a_client_id_go_a_day_after_its_result() {
    let (_folder, mut store, link) = linked("day");
    accept(&mut store, link, &agent(), "a", 1, at(10)).expect("accepted");
    send_it(&mut store, link, 1);
    store
        .conclude_app_sends(link, at(20), &[])
        .expect("concluded");
    let just_before = at(20) + CLIENT_ID_WINDOW - A_MILLISECOND;

    accept(&mut store, link, &agent(), "b", 2, just_before).expect("accepted");
    assert!(kept(&store, link, &agent(), "a").is_some());

    accept(
        &mut store,
        link,
        &agent(),
        "c",
        3,
        just_before + A_MILLISECOND,
    )
    .expect("accepted");

    assert_eq!(kept(&store, link, &agent(), "a"), None);
    assert_eq!(count(&store, Collection::ClientIds), 2);
    assert_eq!(count(&store, Collection::ClientIdOrder), 0);
}

#[test]
fn gives_a_client_id_used_again_after_its_day_to_the_new_send() {
    let (_folder, mut store, link) = linked("again");
    // More than are cleared at once, so that the one used again is still there.
    for number in 1..=6 {
        accept(
            &mut store,
            link,
            &agent(),
            &format!("id-{number}"),
            number,
            at(10),
        )
        .expect("accepted");
        send_it(&mut store, link, number);
        let ended = at(20 + u64::from(number));
        store
            .conclude_app_sends(link, ended, &[])
            .expect("concluded");
    }

    let later = at(30) + CLIENT_ID_WINDOW;
    accept(&mut store, link, &agent(), "id-6", 7, later).expect("accepted");

    let unfinished = Kept::Unfinished {
        send: send_id(7),
        asked: asked("hello"),
    };
    assert_eq!(kept(&store, link, &agent(), "id-6"), Some(unfinished));
    // Its old place in the order went with it.
    store.conclude_app_sends(link, later, &[]).expect("looked");
    assert_eq!(count(&store, Collection::ClientIdOrder), 1);
}

/// Records that stand in for results no app has taken over.
fn fill_results(store: &mut Store, from: u16, to: u16) {
    for first in (from..to).step_by(100) {
        store
            .write(Purpose::NewWork, |transaction| {
                (first..to.min(first + 100)).try_for_each(|number| {
                    transaction.put_record(Collection::Results, send_id(number).bytes(), &[0; 22])
                })
            })
            .expect("stored");
    }
}

/// An app's share: half of 1,000 split between two, and the other half for whoever asks first.
#[test]
fn leaves_each_app_its_share_of_the_room_for_results() {
    let (_folder, mut store, link) = linked("shares");
    fill_results(&mut store, 1_000, 1_749);
    for number in 1_000..1_749_u16 {
        let result = AppResult {
            event: event_of(number),
            send: send_id(number),
            scope: agent(),
            chat: ALEX.into(),
            client_id: client("old"),
            result: SendResult {
                outcome: SendOutcome::Sent,
                reason: None,
                confirmed_parts: 1,
                total_parts: 1,
                members: None,
            },
        };
        store.save_app_result(link, &result).expect("saved");
    }
    accept(&mut store, link, &agent(), "within", 1, at(10)).expect("its last place");

    let beyond = accept(&mut store, link, &agent(), "beyond", 2, at(10));

    assert_eq!(beyond, Err(StoreError::LimitReached(Collection::Results)));
    assert_eq!(
        accept(&mut store, link, &bot(), "beyond", 3, at(10)),
        Ok(())
    );
}

/// Fills the client IDs of the app of `scope`, as sends long finished would.
fn fill_client_ids(store: &mut Store, link: LinkNumber, scope: &ScopeId, count: u32) {
    let prefix = link.key(
        &[
            &[u8::try_from(scope.as_str().len()).expect("short")],
            scope.as_str().as_bytes(),
        ]
        .concat(),
    );
    let mut ended = vec![1];
    ended.extend([0; 16]);
    ended.extend(1_798_000_000_000_u64.to_be_bytes());
    for first in (0..count).step_by(100) {
        store
            .write(Purpose::NewWork, |transaction| {
                (first..count.min(first + 100)).try_for_each(|number| {
                    let key = [prefix.as_slice(), format!("old-{number}").as_bytes()].concat();
                    transaction.put_record(Collection::ClientIds, &key, &ended)
                })
            })
            .expect("stored");
    }
}

#[test]
fn leaves_each_app_its_share_of_the_room_for_client_ids() {
    let (_folder, mut store, link) = linked("ids");
    fill_client_ids(&mut store, link, &agent(), 37_499);
    accept(&mut store, link, &agent(), "within", 1, at(10)).expect("its last place");

    let beyond = accept(&mut store, link, &agent(), "beyond", 2, at(10));

    assert_eq!(beyond, Err(StoreError::LimitReached(Collection::ClientIds)));
    assert_eq!(
        accept(&mut store, link, &bot(), "beyond", 3, at(10)),
        Ok(())
    );
}

#[test]
fn forgets_what_apps_asked_when_the_account_is_linked_anew() {
    let (_folder, mut store, link) = linked("relinked");
    accept(&mut store, link, &agent(), "finished", 1, at(10)).expect("accepted");
    send_it(&mut store, link, 1);
    store
        .conclude_app_sends(link, at(20), &[])
        .expect("concluded");
    accept(&mut store, link, &agent(), "waiting", 2, at(30)).expect("accepted");

    activate(&mut store);

    for collection in [
        Collection::ClientIds,
        Collection::ClientIdOrder,
        Collection::AppSends,
        Collection::AppResults,
        Collection::Results,
        Collection::OutgoingParts,
    ] {
        assert_eq!(count(&store, collection), 0, "{collection:?}");
    }
}

#[test]
fn keeps_a_quote_until_the_send_has_its_result() {
    let (_folder, mut store, link) = linked("quote");
    let quoted = Quoted {
        author: ALEX,
        sent_milliseconds: 1_798_000_000_123,
    };
    accept_with(
        &mut store,
        link,
        &agent(),
        "reply-1",
        1,
        Some(quoted),
        at(10),
    )
    .expect("accepted");

    let read = |store: &mut Store| store.attempt(link, |change| change.quoted_by(send_id(1)));
    assert!(matches!(read(&mut store), Ok(Ok(Some(found))) if found == quoted));

    send_it(&mut store, link, 1);
    store
        .conclude_app_sends(link, at(20), &[])
        .expect("concluded");
    assert!(matches!(read(&mut store), Ok(Ok(None))));
}

#[test]
fn remembers_the_attempts_of_the_last_minute() {
    let (folder, mut store, link) = linked("attempts");
    let attempt = |store: &mut Store, now| {
        let noted = store.attempt(link, |change| change.note_attempt(now));
        assert!(matches!(noted, Ok(Ok(()))), "{noted:?}");
    };
    attempt(&mut store, at(10));
    attempt(&mut store, at(40));
    drop(store);
    let mut store = open(&folder);
    assert_eq!(store.send_attempts(), Ok(vec![at(10), at(40)]));

    attempt(&mut store, at(71));

    assert_eq!(store.send_attempts(), Ok(vec![at(40), at(71)]));
}

#[test]
fn remembers_that_one_attempt_was_allowed() {
    let (folder, mut store, link) = linked("permit");
    let hold = SendHold {
        until: None,
        challenged: Some(link),
        is_attempt_allowed: true,
    };

    store.save_send_hold(hold).expect("saved");
    drop(store);

    assert_eq!(open(&folder).send_hold(), Ok(hold));
}

#[test]
fn keeps_nothing_of_a_send_when_the_storage_is_full() {
    let folder = Folder::new("app-storage");
    let mut store = Store::open(folder.path(), 7_000_000).expect("opens");
    let link = activate(&mut store);
    fill_to_the_last_page(&mut store);

    let refused = accept(&mut store, link, &agent(), "reply-1", 1, at(10));

    assert_eq!(refused, Err(StoreError::Full));
    assert_eq!(kept(&store, link, &agent(), "reply-1"), None);
    assert_eq!(count(&store, Collection::AppSends), 0);
    assert_eq!(count(&store, Collection::OutgoingParts), 0);
}

const STOP_FOLDER: &str = "SIG_COMM_STOP_FOLDER";
/// Each run accepts at most these, so that 100 runs stay within the 500 parts that may wait.
const PER_RUN: usize = 4;

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_accepts_app_sends_until_stopped() {
    let Some(path) = std::env::var_os(STOP_FOLDER) else {
        return;
    };
    let mut store = Store::open(path.as_ref(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let link = store.link().expect("read").expect("linked").number;
    let first = store.app_sends(link).expect("read").len();
    report("accepting");
    for number in first..first + PER_RUN {
        let client_id = format!("c-{number}");
        let number = u16::try_from(number).expect("few");
        accept(&mut store, link, &agent(), &client_id, number, at(10)).expect("accepted");
    }
}

#[test]
fn keeps_an_app_send_whole_or_not_at_all_through_100_forced_stops() {
    let (folder, store, link) = linked("stops");
    drop(store);
    for stop in 0..100_u64 {
        let mut child = run_again("child_accepts_app_sends_until_stopped")
            .env(STOP_FOLDER, folder.path())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the child starts");
        let output = BufReader::new(child.stdout.take().expect("piped"));
        let mut lines = output.lines().map(|line| line.expect("readable"));
        assert!(lines.any(|line| line == "accepting"));
        thread::sleep(Duration::from_micros(stop * 397 % 30_000));
        // It may have finished already.
        let _ended = child.kill();
        child.wait().expect("stopped");

        let store = open(&folder);
        let sends = store.app_sends(link).expect("read").len();
        assert_eq!(count(&store, Collection::OutgoingParts), sends, "{stop}");
        assert_eq!(count(&store, Collection::ClientIds), sends, "{stop}");
        for number in 0..sends {
            let kept = kept(&store, link, &agent(), &format!("c-{number}"));
            assert!(kept.is_some(), "{stop}: {number} of {sends}");
        }
    }
    // Some runs saved something, and some were stopped before they were done.
    let saved = open(&folder).app_sends(link).expect("read").len();
    assert!((1..100 * PER_RUN).contains(&saved), "{saved}");
}
