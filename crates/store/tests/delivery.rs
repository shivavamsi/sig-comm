//! What is owed to each app, in which order, and what is left of it once the app takes it over.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sig_comm_core::account::{Credentials, DeviceId, NewLink};
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::client_request::{ClientId, ScopeId};
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::send_state::{Quoted, SendId, SendOutcome, SendResult};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_store::{AppResult, Owed, Owner, Purpose, Store};
use support::{Folder, fill_to_the_last_page};

const ALEX: AccountId = AccountId::from_bytes([0x1a; 16]);
const SAM: AccountId = AccountId::from_bytes([0x5a; 16]);
const AGENTS_CHAT: AssignmentId = AssignmentId::from_bytes([3; 16]);
const AGENTS_OTHER_CHAT: AssignmentId = AssignmentId::from_bytes([4; 16]);
const A_DAY: Duration = Duration::from_hours(24);
const A_MILLISECOND: Duration = Duration::from_millis(1);

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_798_000_000 + seconds)
}

fn scope(text: &str) -> ScopeId {
    ScopeId::parse(text).expect("a scope")
}

fn new_link() -> NewLink {
    NewLink {
        credentials: Credentials {
            account: AccountId::from_bytes([0xa1; 16]),
            device: DeviceId::new(2).expect("a device"),
            password: "password".to_owned(),
        },
        phone_identity: AccountId::from_bytes([0xb2; 16]),
        records: Vec::new(),
    }
}

fn linked(name: &str) -> (Folder, Store, LinkNumber) {
    let folder = Folder::new(name);
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let link = store.activate(&new_link(), at(0)).expect("linked");
    (folder, store, link)
}

fn message(number: u8, sender: AccountId, assignment: AssignmentId) -> IncomingEvent {
    IncomingEvent {
        id: EventId::from_bytes([number; 16]),
        server_id: ServerId::from_bytes([number; 16]),
        sender,
        chat: sender.into(),
        approval: ApprovalId::from_bytes([9; 16]),
        assignment: Some(assignment),
        sent_at: Some(at(1)),
        received_at: at(2),
        text: TextMessage::new(format!("message {number}")).expect("a text"),
    }
}

fn result(number: u8, scope_of: &str, chat: AccountId) -> AppResult {
    AppResult {
        event: EventId::from_bytes([number; 16]),
        send: SendId::from_bytes([number; 16]),
        scope: scope(scope_of),
        chat: chat.into(),
        client_id: ClientId::parse("reply-1").expect("an ID"),
        result: SendResult {
            outcome: SendOutcome::Sent,
            reason: None,
            confirmed_parts: 1,
            total_parts: 1,
            members: None,
        },
    }
}

fn save(store: &mut Store, link: LinkNumber, event: &IncomingEvent) {
    store
        .take_in(link, |change| change.save_event(event))
        .expect("stored")
        .expect("saved");
}

/// The agent has Alex's chat and one more. The terminal has Sam's.
struct Agent {
    scope: ScopeId,
}

impl Agent {
    fn new() -> Self {
        Self {
            scope: scope("agent-scope"),
        }
    }

    fn owner(&self) -> Owner<'_> {
        Owner {
            scope: &self.scope,
            assignments: &[AGENTS_CHAT, AGENTS_OTHER_CHAT],
            chat: None,
        }
    }

    fn owed(&self, store: &Store, link: LinkNumber) -> Vec<u8> {
        owed_to(store, link, &self.owner())
    }
}

fn owed_to(store: &Store, link: LinkNumber, owner: &Owner<'_>) -> Vec<u8> {
    let owed = store.owed(link, owner).expect("read");
    owed.into_iter().map(|event| event.bytes()[0]).collect()
}

fn acknowledged(
    store: &mut Store,
    link: LinkNumber,
    owner: &Owner<'_>,
    number: u8,
    when: SystemTime,
) -> bool {
    let event = EventId::from_bytes([number; 16]);
    store
        .acknowledge(link, owner, event, when)
        .expect("decided")
}

/// Alex's chat has two messages and a result, and Sam's one of each.
fn filled(name: &str) -> (Folder, Store, LinkNumber) {
    let (folder, mut store, link) = linked(name);
    save(&mut store, link, &message(1, ALEX, AGENTS_CHAT));
    let sams = AssignmentId::from_bytes([7; 16]);
    save(&mut store, link, &message(2, SAM, sams));
    store
        .save_app_result(link, &result(3, "agent-scope", ALEX))
        .expect("saved");
    store
        .save_app_result(link, &result(4, "terminal-scope", SAM))
        .expect("saved");
    save(&mut store, link, &message(5, ALEX, AGENTS_CHAT));
    (folder, store, link)
}

#[test]
fn owes_an_app_its_messages_and_results_in_the_order_they_were_saved() {
    let (folder, store, link) = filled("owed");
    drop(store);
    let store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    let agent = Agent::new();

    assert_eq!(agent.owed(&store, link), [1, 3, 5]);
    let third = EventId::from_bytes([3; 16]);
    assert_eq!(
        store.owed_item(link, &agent.owner(), third),
        Ok(Some(Owed::Result(result(3, "agent-scope", ALEX))))
    );
    let first = EventId::from_bytes([1; 16]);
    assert_eq!(
        store.owed_item(link, &agent.owner(), first),
        Ok(Some(Owed::Message(message(1, ALEX, AGENTS_CHAT))))
    );
}

#[test]
fn owes_a_connection_for_one_chat_nothing_of_another() {
    let (_folder, mut store, link) = filled("one-chat");
    save(&mut store, link, &message(6, SAM, AGENTS_OTHER_CHAT));
    let agent = Agent::new();
    let owner = Owner {
        assignments: &[AGENTS_OTHER_CHAT],
        chat: Some(SAM.into()),
        ..agent.owner()
    };

    assert_eq!(owed_to(&store, link, &owner), [6]);
    let alexs = EventId::from_bytes([3; 16]);
    assert_eq!(store.owed_item(link, &owner, alexs), Ok(None));
    assert!(!acknowledged(&mut store, link, &owner, 3, at(9)));
    assert!(!acknowledged(&mut store, link, &owner, 1, at(9)));
}

#[test]
fn owes_a_result_to_the_app_that_sent_after_its_chat_is_gone() {
    let (_folder, mut store, link) = filled("result-after");
    let agent = Agent::new();
    let owner = Owner {
        assignments: &[],
        ..agent.owner()
    };

    assert_eq!(owed_to(&store, link, &owner), [3]);
    assert!(acknowledged(&mut store, link, &owner, 3, at(9)));
    assert_eq!(owed_to(&store, link, &owner), []);
}

#[test]
fn removes_a_taken_message_and_accepts_the_same_again_for_a_day() {
    let (folder, mut store, link) = filled("taken");
    let agent = Agent::new();

    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(9)));
    assert!(acknowledged(&mut store, link, &agent.owner(), 3, at(9)));

    drop(store);
    let mut store = Store::open(folder.path(), DEFAULT_DATA_BUDGET_BYTES).expect("opens");
    assert_eq!(agent.owed(&store, link), [5]);
    let texts: Vec<String> = store
        .waiting_events(link)
        .expect("read")
        .iter()
        .map(|event| event.text.as_str().to_owned())
        .collect();
    assert_eq!(texts, ["message 2", "message 5"]);
    let last = at(9) + A_DAY - A_MILLISECOND;
    assert!(acknowledged(&mut store, link, &agent.owner(), 1, last));
    assert!(acknowledged(&mut store, link, &agent.owner(), 3, last));
    // A clock set back cannot make it forget.
    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(1)));
    let too_late = at(9) + A_DAY;
    assert!(!acknowledged(&mut store, link, &agent.owner(), 1, too_late));
}

#[test]
fn refuses_to_give_up_what_is_not_the_apps_own() {
    let (_folder, mut store, link) = filled("others");
    let agent = Agent::new();
    let stranger = Agent {
        scope: scope("another-scope"),
    };
    let strangers = Owner {
        assignments: &[],
        ..stranger.owner()
    };

    for number in [2, 4, 99] {
        assert!(
            !acknowledged(&mut store, link, &agent.owner(), number, at(9)),
            "{number}"
        );
    }
    assert!(!acknowledged(&mut store, link, &strangers, 3, at(9)));
    assert_eq!(agent.owed(&store, link), [1, 3, 5]);

    // Nor does another app learn that the owner took it.
    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(9)));
    assert!(!acknowledged(&mut store, link, &strangers, 1, at(9)));
}

#[test]
fn keeps_the_order_when_the_last_place_is_used_again() {
    let (_folder, mut store, link) = linked("places");
    let agent = Agent::new();
    save(&mut store, link, &message(1, ALEX, AGENTS_CHAT));
    save(&mut store, link, &message(2, ALEX, AGENTS_CHAT));
    assert!(acknowledged(&mut store, link, &agent.owner(), 2, at(9)));

    store
        .save_app_result(link, &result(3, "agent-scope", ALEX))
        .expect("saved");
    save(&mut store, link, &message(4, ALEX, AGENTS_CHAT));

    assert_eq!(agent.owed(&store, link), [1, 3, 4]);
}

#[test]
fn takes_over_when_no_new_work_fits() {
    let (_folder, mut store, link) = filled("taken-full");
    let agent = Agent::new();
    fill_to_the_last_page(&mut store);

    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(9)));
}

/// The IDs that are remembered are written as `acknowledge` writes them, as taking 10,000 events
/// over one by one would take minutes.
#[test]
fn remembers_10_000_acknowledged_ids_and_lets_the_oldest_go() {
    let (_folder, mut store, link) = linked("remembered");
    let agent = Agent::new();
    let id = |number: u16| {
        let mut bytes = [0xee; 16];
        bytes[..2].copy_from_slice(&number.to_be_bytes());
        bytes
    };
    let numbers: Vec<u16> = (0..10_000).collect();
    for chunk in numbers.chunks(50) {
        store
            .write(Purpose::NewWork, |transaction| {
                for &number in chunk {
                    let when = 1_798_000_000_000 + u64::from(number);
                    let when = when.to_be_bytes();
                    let scope = agent.scope.as_str();
                    let length = u8::try_from(scope.len()).expect("short");
                    let record =
                        [when.as_slice(), ALEX.bytes(), &[length], scope.as_bytes()].concat();
                    let found = link.key(&id(number));
                    transaction.put_record(Collection::AcknowledgedIds, &found, &record)?;
                    let order = link.key(&[when.as_slice(), &id(number)].concat());
                    transaction.put_record(Collection::AcknowledgedOrder, &order, &[])?;
                }
                Ok(())
            })
            .expect("written");
    }
    let remembered = |store: &mut Store, number: u16| {
        let event = EventId::from_bytes(id(number));
        store
            .acknowledge(link, &agent.owner(), event, at(20))
            .expect("decided")
    };
    assert!(remembered(&mut store, 0));
    save(&mut store, link, &message(1, ALEX, AGENTS_CHAT));

    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(20)));

    assert!(!remembered(&mut store, 0), "the oldest made room");
    assert!(remembered(&mut store, 1));
}

#[test]
fn keeps_nothing_owed_or_remembered_after_a_relink() {
    let (_folder, mut store, link) = filled("relinked");
    let agent = Agent::new();
    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(9)));

    let sends = SendId::from_bytes([3; 16]);
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::Results, sends.bytes(), &[0; 22])
        })
        .expect("written");

    let next = store.activate(&new_link(), at(10)).expect("linked");
    store.retire_earlier_links().expect("retired");

    let kept = store.read(|transaction| transaction.record(Collection::Results, sends.bytes()));
    assert_eq!(kept, Ok(None), "no app will take the result over");

    for link in [link, next] {
        assert_eq!(agent.owed(&store, link), []);
        assert!(!acknowledged(&mut store, link, &agent.owner(), 1, at(11)));
    }
}

#[test]
fn discards_the_results_that_no_app_can_take_over() {
    let (_folder, mut store, link) = filled("outside");
    let agent = Agent::new();

    store
        .discard_results_outside(link, &[scope("terminal-scope")])
        .expect("discarded");

    assert_eq!(agent.owed(&store, link), [1, 5]);
    let terminals = scope("terminal-scope");
    let terminal = Owner {
        scope: &terminals,
        assignments: &[],
        chat: None,
    };
    assert_eq!(owed_to(&store, link, &terminal), [4]);
}

#[test]
fn offers_for_a_quote_only_a_waiting_message_of_that_chat_and_app() {
    let (_folder, mut store, link) = linked("quotable");
    let sent = |number: u8, seconds| IncomingEvent {
        sent_at: seconds,
        ..message(number, ALEX, AGENTS_CHAT)
    };
    save(&mut store, link, &sent(1, Some(at(1))));
    save(&mut store, link, &sent(2, None));
    // Two that say they were sent at the same time cannot be told apart by it.
    save(&mut store, link, &sent(3, Some(at(3))));
    save(&mut store, link, &sent(4, Some(at(3))));
    let agent = Agent::new();
    let quotable = |store: &Store, chat: AccountId, number: u8, owner: &Owner<'_>| {
        let event = EventId::from_bytes([number; 16]);
        store
            .quotable(link, owner, chat.into(), event)
            .expect("read")
    };
    let first = Quoted {
        author: ALEX,
        sent_milliseconds: 1_798_000_001_000,
    };

    assert_eq!(quotable(&store, ALEX, 1, &agent.owner()), Some(first));
    for number in [2, 3, 4, 9] {
        assert_eq!(quotable(&store, ALEX, number, &agent.owner()), None);
    }
    assert_eq!(quotable(&store, SAM, 1, &agent.owner()), None);
    let other = Owner {
        scope: &scope("terminal-scope"),
        assignments: &[AssignmentId::from_bytes([7; 16])],
        chat: None,
    };
    assert_eq!(quotable(&store, ALEX, 1, &other), None);

    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(10)));
    assert_eq!(quotable(&store, ALEX, 1, &agent.owner()), None);
}

#[test]
fn shared_body_survives_first_ack_and_is_removed_after_last_listener() {
    let (_folder, mut store, link) = linked("shared");
    let mut text = message(1, ALEX, AGENTS_CHAT);
    text.text = TextMessage::new("x".repeat(65_536)).expect("maximum text");
    let copies: Vec<_> = (2..=16)
        .map(|id| {
            (
                AssignmentId::from_bytes([id + 10; 16]),
                EventId::from_bytes([id; 16]),
            )
        })
        .collect();
    store
        .take_in(link, |change| change.save_for_listeners(&text, &copies))
        .expect("stored")
        .expect("saved");
    let agent = Agent::new();
    assert!(
        store
            .quotable(link, &agent.owner(), ALEX.into(), text.id)
            .expect("quote")
            .is_some()
    );
    assert!(acknowledged(&mut store, link, &agent.owner(), 1, at(3)));
    for (assignment, event) in copies {
        let scope = scope("other");
        let owner = Owner {
            scope: &scope,
            assignments: &[assignment],
            chat: None,
        };
        assert!(
            store
                .has_delivery(link, text.server_id, at(4))
                .expect("known")
        );
        let Some(Owed::Message(item)) = store.owed_item(link, &owner, event).expect("read") else {
            panic!("missing shared event");
        };
        assert_eq!(item.id, event);
        assert_eq!(item.assignment, Some(assignment));
        assert_eq!(item.text, text.text);
        assert!(
            store
                .acknowledge(link, &owner, event, at(5))
                .expect("taken")
        );
    }
    assert_eq!(store.waiting_events(link).expect("read"), []);
    assert!(
        !store
            .has_delivery(link, text.server_id, at(6))
            .expect("gone")
    );
}
