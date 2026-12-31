//! What a connected app is sent, in which order, and what it takes over.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{ChatKind, MessageNotice, Notification, Outcome};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::client_request::{ClientId, ScopeId};
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::limits::Collection;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::send_state::{FailureReason, SendId, SendOutcome, SendResult};
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_signal::simulation::SimulatedContact;
use sig_comm_signal::simulation::messages::{Written, sent_by_phone};
use sig_comm_store::{AppResult, Purpose, Store};
use support::apps::{
    AGENT, ALEX, App, Receiving, TERMINAL, TWO_APPS, an_identity, installed, wait_until,
};
use support::{Base, FIRST_ACCOUNT, RunningDaemon, asks, report, surroundings};

/// The agent has both chats and the terminal has none.
const BOTH_CHATS: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex", "sam"]

[apps.terminal]
user_id = 503
"#;

fn link_of(store: &Store) -> LinkNumber {
    store.link().expect("read").expect("linked").number
}

fn assignment_of(store: &Store, chat: AccountId) -> AssignmentId {
    let routes = store.routes(link_of(store)).expect("read");
    routes.assignment_of(chat.into()).expect("assigned").id
}

/// Saves a message of alex's as receiving would have, with the times given.
fn save_message(base: &Base, number: u8, sent: Option<SystemTime>, received: SystemTime) {
    let mut store = base.store();
    let event = IncomingEvent {
        id: EventId::from_bytes([number; 16]),
        server_id: ServerId::from_bytes([number; 16]),
        sender: ALEX,
        chat: ALEX.into(),
        approval: ApprovalId::from_bytes([ALEX.bytes()[0]; 16]),
        assignment: Some(assignment_of(&store, ALEX)),
        sent_at: sent,
        received_at: received,
        text: TextMessage::new(format!("message {number}")).expect("a text"),
    };
    store
        .take_in(link_of(&store), |change| change.save_event(&event))
        .expect("stored")
        .expect("saved");
}

/// A result of a send of the app with `scope`, as sending will save it.
fn save_result(base: &Base, scope: &str, number: u8) {
    let mut store = base.store();
    let link = link_of(&store);
    let result = AppResult {
        event: EventId::from_bytes([number; 16]),
        send: SendId::from_bytes([number; 16]),
        scope: ScopeId::parse(scope).expect("a scope"),
        chat: ALEX.into(),
        client_id: ClientId::parse("reply-1").expect("an ID"),
        result: SendResult {
            outcome: SendOutcome::Unknown,
            reason: Some(FailureReason::Uncertain),
            confirmed_parts: 1,
            total_parts: 2,
            members: None,
        },
    };
    store.save_app_result(link, &result).expect("saved");
}

fn written_id(number: u8) -> String {
    EventId::from_bytes([number; 16]).to_string()
}

#[test]
fn ends_the_replay_once_when_nothing_waits() {
    let (base, host) = installed(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");

    assert_eq!(agent.notification(), Notification::ReplayEnd {});

    agent.write(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"health\",\"params\":{}}\n");
    let next = agent.next_bytes().expect("an answer");
    assert!(
        next.starts_with(b"{\"jsonrpc\":\"2.0\",\"id\":2,\"result\""),
        "nothing else was sent first"
    );
    drop(daemon);
}

#[test]
fn replays_what_waited_in_saved_order_and_then_sends_what_arrives() {
    let mut receiving = Receiving::start(BOTH_CHATS);
    let listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("one");
    receiving.sam_writes("two");
    receiving.alex_writes("three");
    drop(listener);

    let mut agent = receiving.introduced(AGENT, "agent", None);

    let first = agent.message();
    assert_eq!(first.text, "one");
    assert_eq!(first.chat_kind, ChatKind::Direct);
    let chat = (first.chat.as_str(), first.chat_id.as_str());
    assert_eq!(chat, ("alex", ALEX.to_string().as_str()));
    assert_eq!(first.sender_id, ALEX.to_string());
    assert_eq!(first.sender_alias.as_deref(), Some("alex"));
    assert!(first.event_id.starts_with("e-"), "{}", first.event_id);
    assert!(first.sent_at_ms.is_some() && !first.delayed, "{first:?}");
    assert_eq!(agent.replayed(), ["two", "three"]);

    receiving.alex_writes("four");
    assert_eq!(agent.message().text, "four");
}

#[test]
fn puts_what_arrives_during_a_replay_after_its_end() {
    let mut receiving = Receiving::start(TWO_APPS);
    // Long ones, so that the daemon is still writing them when another arrives.
    let long: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|letter| letter.repeat(60_000))
        .collect();
    let listener = receiving.introduced(AGENT, "agent", None);
    for text in &long {
        receiving.alex_writes(text);
    }
    drop(listener);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.message().text, long[0]);

    receiving.alex_writes("meanwhile");

    assert_eq!(agent.replayed(), long[1..]);
    assert_eq!(agent.message().text, "meanwhile");
}

#[test]
fn gives_a_connection_for_one_chat_that_chat_alone() {
    let mut receiving = Receiving::start(BOTH_CHATS);
    let listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("from alex");
    receiving.sam_writes("from sam");
    drop(listener);

    let mut agent = receiving.introduced(AGENT, "agent", Some("sam"));
    assert_eq!(agent.replayed(), ["from sam"]);
    receiving.alex_writes("more from alex");
    receiving.sam_writes("more from sam");
    assert_eq!(agent.message().text, "more from sam");
    drop(agent);

    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(
        agent.replayed(),
        ["from alex", "from sam", "more from sam"],
        "what was not acknowledged comes again"
    );
}

#[test]
fn gives_a_result_to_the_app_that_sent_also_once_it_has_lost_the_chat() {
    let (base, host) = installed(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let scope = agent.introduce("agent").scope_id;
    drop(agent);
    drop(daemon);
    save_result(&base, &scope, 7);
    base.write_settings("[apps.agent]\nuser_id = 502\n[apps.terminal]\nuser_id = 503\n");
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));

    let mut terminal = App::connect(&base.layout(), &host, TERMINAL);
    let _welcome = terminal.introduce("terminal");
    assert_eq!(terminal.notification(), Notification::ReplayEnd {});
    assert_eq!(terminal.ack(&written_id(7)), Err("unknown_event"));

    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");
    let result = agent.delivery();
    assert_eq!(result.event_id, written_id(7));
    assert_eq!(result.send_id, SendId::from_bytes([7; 16]).to_string());
    assert_eq!(result.client_id, "reply-1");
    assert_eq!(result.outcome, Outcome::Unknown);
    assert_eq!(result.reason.as_deref(), Some("uncertain"));
    assert_eq!((result.confirmed_parts, result.total_parts), (1, 2));
    assert_eq!(
        (result.accepted_members, result.total_members),
        (None, None)
    );
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    assert_eq!(agent.ack(&result.event_id), Ok(()));
    drop(daemon);
}

#[test]
fn takes_an_acknowledgement_once_and_again_and_only_from_the_owner() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("for the agent");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let message = agent.message();
    assert_eq!(agent.notification(), Notification::ReplayEnd {});

    let mut terminal = receiving.connect(TERMINAL);
    let _welcome = terminal.introduce("terminal");
    assert_eq!(terminal.ack(&message.event_id), Err("unknown_event"));
    assert_eq!(agent.ack(&written_id(0x99)), Err("unknown_event"));
    assert_eq!(agent.ack("e-1"), Err("unknown_event"));

    assert_eq!(agent.ack(&message.event_id), Ok(()));
    assert_eq!(agent.ack(&message.event_id), Ok(()));
    assert_eq!(terminal.ack(&message.event_id), Err("unknown_event"));
    drop((agent, terminal));

    receiving.stop();
    let store = receiving.base.store();
    let waiting = store.waiting_events(link_of(&store)).expect("read");
    assert_eq!(waiting, [], "the text is gone");
}

#[test]
fn takes_no_acknowledgement_for_another_chat_than_the_connection_is_for() {
    let mut receiving = Receiving::start(BOTH_CHATS);
    receiving.leave_for_agent("from alex");
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let message = agent.message();
    drop(agent);

    let mut for_sam = receiving.introduced(AGENT, "agent", Some("sam"));
    assert_eq!(for_sam.ack(&message.event_id), Err("unknown_event"));
}

#[test]
fn marks_a_message_delayed_while_the_time_cannot_be_checked() {
    let (base, host) = installed(TWO_APPS);
    drop(RunningDaemon::start(&base, Arc::clone(&host)));
    let now = SystemTime::now();
    save_message(&base, 1, Some(now), now);
    // Out of reach, Signal never confirms the time.
    let out_of_reach = surroundings(Arc::clone(&host));
    out_of_reach.signal.set_reachable(false);
    let daemon = RunningDaemon::start_against(&base, out_of_reach);
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");

    let message = agent.message();

    assert!(message.delayed);
    let since_1970 = now.duration_since(UNIX_EPOCH).expect("after 1970");
    let milliseconds = u64::try_from(since_1970.as_millis()).expect("in range");
    assert_eq!(message.sent_at_ms, Some(milliseconds));
    drop(daemon);
}

/// Run by hand on a release build: the target is 50 ms from arrival to the app.
#[test]
#[ignore = "a measurement, run by hand"]
fn measures_the_time_from_arrival_to_a_reading_app() {
    let settings = format!("sender_messages_per_minute = 1000\n{TWO_APPS}");
    let mut receiving = Receiving::start(&settings);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    let mut taken: Vec<Duration> = (0..200)
        .map(|number| {
            let envelope = receiving.alex.writes(&Written::text(&format!("{number}")));
            let started = Instant::now();
            receiving.signal.send(&envelope);
            let message = agent.message();
            let took = started.elapsed();
            assert_eq!(agent.ack(&message.event_id), Ok(()));
            took
        })
        .collect();
    taken.sort_unstable();
    let at = |percent: usize| taken[taken.len() * percent / 100 - 1];
    report(&format!(
        "arrival to app: median {:?}, p99 {:?}, longest {:?}",
        at(50),
        at(99),
        at(100)
    ));
}

/// Both apps have alex.
const BOTH_APPS_ON_ALEX: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex"]

[apps.terminal]
user_id = 503
chats = ["alex", "sam"]
"#;

/// The next message, past the end of a replay.
fn next_message(app: &mut App) -> MessageNotice {
    loop {
        match app.notification() {
            Notification::Message(message) => return message,
            Notification::ReplayEnd {} | Notification::Health { .. } => {}
            other @ Notification::Delivery(_) => panic!("no message: {other:?}"),
        }
    }
}

fn counted(reasons: &[(&str, u64)]) -> BTreeMap<String, u64> {
    reasons
        .iter()
        .map(|&(reason, count)| (reason.to_owned(), count))
        .collect()
}

fn owners_text(receiving: &Receiving, phone: &mut SimulatedContact, text: &str) {
    receiving.owner_writes(phone, ALEX, &Written::text(text));
}

#[test]
fn shows_every_app_of_a_chat_what_the_owner_wrote_on_another_device() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);

    owners_text(&receiving, &mut phone, "on my way");

    let to_agent = next_message(&mut agent);
    let to_terminal = next_message(&mut terminal);
    for message in [&to_agent, &to_terminal] {
        assert_eq!(message.text, "on my way");
        assert_eq!(message.chat_kind, ChatKind::Direct);
        assert_eq!(message.chat, "alex");
        assert_eq!(message.chat_id, ALEX.to_string());
        assert_eq!(message.sender_id, FIRST_ACCOUNT.to_string());
        assert_eq!(message.sender_alias, None);
        assert!(message.is_own && !message.delayed, "{message:?}");
    }
    assert_ne!(to_agent.event_id, to_terminal.event_id);
    assert_eq!(agent.ack(&to_agent.event_id), Ok(()));

    receiving.alex_writes("see you");
    let theirs = next_message(&mut agent);
    assert_eq!((theirs.text.as_str(), theirs.is_own), ("see you", false));
    // What one app acknowledged the other still has.
    drop(terminal);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), ["on my way", "see you"]);
    assert_eq!(receiving.discarded(), counted(&[]));
}

#[test]
fn keeps_the_owners_waiting_texts_through_a_restart() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let listener = receiving.introduced(AGENT, "agent", None);
    owners_text(&receiving, &mut phone, "on my way");
    drop(listener);

    receiving.restart();

    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), ["on my way"]);
    assert_eq!(receiving.discarded(), counted(&[]));
}

#[test]
fn holds_the_owners_own_texts_to_no_limit_a_minute() {
    let settings = format!("sender_messages_per_minute = 2\n{BOTH_APPS_ON_ALEX}");
    let mut receiving = Receiving::start(&settings);
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);

    for text in ["one", "two", "three"] {
        owners_text(&receiving, &mut phone, text);
    }
    for text in ["four", "five", "six"] {
        receiving.alex_writes(text);
    }
    owners_text(&receiving, &mut phone, "seven");

    let texts: Vec<_> = (0..6).map(|_| next_message(&mut agent).text).collect();
    assert_eq!(texts, ["one", "two", "three", "four", "five", "seven"]);
    assert_eq!(receiving.discarded(), counted(&[("rate_limited", 1)]));
}

#[test]
fn never_gives_back_what_the_daemons_own_device_is_said_to_have_sent() {
    let receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let echo = Written::text("sent by sig-comm");

    // The daemon is the account's second device.
    let envelope = phone.sends_openly(2, |sent| sent_by_phone(ALEX, &echo, sent));
    receiving.delivers(&envelope);
    owners_text(&receiving, &mut phone, "from the phone");

    assert_eq!(next_message(&mut agent).text, "from the phone");
    assert_eq!(receiving.discarded(), counted(&[]));
}

#[test]
fn ignores_what_the_owner_writes_to_a_chat_that_is_not_approved() {
    let receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let stranger = AccountId::from_bytes([0x4d; 16]);

    for unapproved in [stranger, FIRST_ACCOUNT] {
        receiving.owner_writes(&mut phone, unapproved, &Written::text("private"));
    }
    owners_text(&receiving, &mut phone, "to alex");

    assert_eq!(next_message(&mut agent).text, "to alex");
    assert_eq!(receiving.discarded(), counted(&[]));
}

#[test]
fn counts_what_the_owner_writes_while_no_app_listens_once() {
    let receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();

    owners_text(&receiving, &mut phone, "to nobody");

    assert_eq!(receiving.discarded(), counted(&[("no_listener", 1)]));
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
}

#[test]
fn withholds_what_the_owner_writes_to_a_suspended_contact() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let listener = receiving.introduced(AGENT, "agent", None);
    owners_text(&receiving, &mut phone, "queued");
    drop(listener);
    receiving.stop();
    let mut store = receiving.base.store();
    let link = link_of(&store);
    store
        .suspend(link, FIRST_ACCOUNT, ALEX, an_identity(), SystemTime::now())
        .expect("suspended");
    drop(store);
    receiving.restart();

    let mut agent = receiving.introduced(AGENT, "agent", None);
    owners_text(&receiving, &mut phone, "while suspended");

    assert_eq!(agent.replayed(), Vec::<String>::new());
    assert_eq!(receiving.discarded(), counted(&[("withdrawn", 2)]));
}

#[test]
fn keeps_the_owners_texts_from_an_app_that_does_not_take_them() {
    let settings = BOTH_APPS_ON_ALEX.replace(
        "user_id = 502\n",
        "user_id = 502\nreceive_own_messages = false\n",
    );
    let mut receiving = Receiving::start(&settings);
    let mut phone = receiving.phone();
    let mut agent = receiving.introduced(AGENT, "agent", None);

    // Only an app that does not take them is there.
    owners_text(&receiving, &mut phone, "alone");
    assert_eq!(receiving.discarded(), counted(&[("no_listener", 1)]));

    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    owners_text(&receiving, &mut phone, "mine");
    receiving.alex_writes("theirs");

    assert_eq!(next_message(&mut terminal).text, "mine");
    assert_eq!(next_message(&mut terminal).text, "theirs");
    assert_eq!(next_message(&mut agent).text, "theirs");
    assert_eq!(receiving.discarded(), counted(&[("no_listener", 1)]));
}

/// Fills the table of suspensions, so that no other can be saved.
fn fill_suspensions(store: &mut Store) {
    let numbers: Vec<u16> = (0..1_000).collect();
    for batch in numbers.chunks(100) {
        store
            .write(Purpose::Completion, |transaction| {
                for number in batch {
                    let [high, low] = number.to_be_bytes();
                    let other = AccountId::from_bytes([
                        high, low, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9,
                    ]);
                    let key = Store::suspension_key(FIRST_ACCOUNT, other);
                    transaction.put_record(Collection::Suspensions, &key, &[5; 33])?;
                }
                Ok(())
            })
            .expect("saved");
    }
}

#[test]
fn holds_back_the_owners_texts_to_a_contact_whose_suspension_cannot_be_saved() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_ALEX);
    let mut phone = receiving.phone();
    let listener = receiving.introduced(AGENT, "agent", None);
    owners_text(&receiving, &mut phone, "queued");
    drop(listener);
    receiving.stop();
    fill_suspensions(&mut receiving.base.store());
    receiving.restart();

    receiving.alex.change_identity();
    receiving.signal.send(&receiving.alex.first_message());
    wait_until("the suspension to fail", || {
        let (_, answer) = asks(&receiving.base, &receiving.host, &Request::Status {});
        let Answer::Ok { result } = answer else {
            panic!("no status: {answer:?}");
        };
        !StatusReport::from_result(result).expect("a status").ready
    });

    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
}

/// Both apps have the own chat, and the agent takes none of the owner's texts.
const BOTH_APPS_ON_NOTES: &str = r#"
[apps.agent]
user_id = 502
chats = ["notes"]
receive_own_messages = false

[apps.terminal]
user_id = 503
chats = ["notes"]
"#;

#[test]
fn gives_a_note_to_each_app_that_takes_the_owners_texts_once() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_NOTES);
    let mut phone = receiving.approve_notes();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), Vec::<String>::new());

    let written = Written::text("buy milk");
    let envelope = phone.seals(|sent| sent_by_phone(FIRST_ACCOUNT, &written, sent));
    receiving.delivers(&envelope);

    let note = next_message(&mut terminal);
    let own = FIRST_ACCOUNT.to_string();
    assert_eq!(
        (note.chat.as_str(), note.text.as_str()),
        ("notes", "buy milk")
    );
    assert_eq!(
        (note.chat_id.as_str(), note.sender_id.as_str()),
        (own.as_str(), own.as_str())
    );
    assert_eq!(
        (note.sender_alias, note.is_own, note.chat_kind),
        (None, true, ChatKind::Direct)
    );
    drop(terminal);
    // Delivered again, it is the same note, and it waits through a restart.
    receiving.signal.send(&envelope);
    receiving.restart();
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), ["buy milk"]);
    drop(agent);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    assert_eq!(receiving.discarded(), BTreeMap::new());
}

#[test]
fn counts_a_note_that_no_app_listens_for_and_keeps_none_from_before_approval() {
    let mut receiving = Receiving::start(BOTH_APPS_ON_NOTES);
    let mut early = receiving.phone();
    receiving.owner_writes(&mut early, FIRST_ACCOUNT, &Written::text("before approval"));
    assert_eq!(receiving.discarded(), BTreeMap::new());
    let mut phone = receiving.approve_notes();
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), Vec::<String>::new());
    drop(terminal);

    receiving.owner_writes(&mut phone, FIRST_ACCOUNT, &Written::text("to nobody"));

    assert_eq!(receiving.discarded().get("no_listener"), Some(&1));
}
