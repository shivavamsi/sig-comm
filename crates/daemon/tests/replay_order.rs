//! What stays owed to an app across dropped connections, restarts, lost trust and removal, and
//! what never passes to anyone else.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{MessageNotice, Notification};
use sig_comm_contract::reload::{Removal, RemovedApp};
use sig_comm_contract::status::{StatusReport, Totals};
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_core::delivery_identity::ServerId;
use sig_comm_core::host::{Caller, ROOT_USER};
use sig_comm_core::limits::Collection;
use sig_comm_core::link::AccountId;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::text_message::{EventId, IncomingEvent, TextMessage};
use sig_comm_core::trust::ApprovalId;
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_store::{Purpose, Store, StoreError};
use support::apps::{
    AGENT, ALEX, App, Moving, Receiving, SAM, TERMINAL, TWO_APPS, an_identity, approve, installed,
    introduced, link_of, link_to, wait_until,
};
use support::{
    Base, FIRST_ACCOUNT, FakeHost, RunningDaemon, asks, decide, discarding, removal_of, set,
    surroundings,
};

const TERMINAL_ALONE: &str = r#"
[apps.terminal]
user_id = 503
chats = ["sam"]
"#;

const TERMINAL_TAKES_ALEX: &str = r#"
[apps.terminal]
user_id = 503
chats = ["sam", "alex"]
"#;

/// Saves messages of `chat` as receiving would have, one for each number.
fn leave(base: &Base, chat: AccountId, numbers: &[u16], sent: Option<SystemTime>, size: usize) {
    let mut store = base.store();
    let link = link_of(&store);
    let routes = store.routes(link).expect("read");
    let assignment = routes.assignment_of(chat.into()).expect("assigned").id;
    let received = SystemTime::now();
    for chunk in numbers.chunks(if size > 1_000 { 1 } else { 40 }) {
        store
            .take_in(link, |change| {
                for &number in chunk {
                    let mut id = [chat.bytes()[0]; 16];
                    id[..2].copy_from_slice(&number.to_be_bytes());
                    change.save_event(&IncomingEvent {
                        id: EventId::from_bytes(id),
                        server_id: ServerId::from_bytes(id),
                        sender: chat,
                        chat: chat.into(),
                        approval: ApprovalId::from_bytes([chat.bytes()[0]; 16]),
                        assignment: Some(assignment),
                        sent_at: sent,
                        received_at: received,
                        text: TextMessage::new(format!("{number:->size$}")).expect("a text"),
                    })?;
                }
                Ok::<(), StoreError>(())
            })
            .expect("stored")
            .expect("saved");
    }
}

/// A linked computer on which both apps have been admitted once, and nothing waits.
fn admitted() -> (Base, Arc<FakeHost>) {
    let (base, host) = installed(TWO_APPS);
    drop(RunningDaemon::start(&base, Arc::clone(&host)));
    (base, host)
}

/// The messages up to the end of the replay.
fn replay(app: &mut App) -> Vec<MessageNotice> {
    let mut messages = Vec::new();
    loop {
        match app.notification() {
            Notification::Message(message) => messages.push(message),
            Notification::Health { .. } => {}
            Notification::ReplayEnd {} => return messages,
            other @ Notification::Delivery(_) => panic!("not replayed: {other:?}"),
        }
    }
}

fn ids(messages: &[MessageNotice]) -> Vec<String> {
    messages
        .iter()
        .map(|message| message.event_id.clone())
        .collect()
}

fn agent(base: &Base, host: &FakeHost) -> App {
    introduced(&base.layout(), host, AGENT, "agent", None).0
}

fn waiting(base: &Base) -> usize {
    let store = base.store();
    store.waiting_events(link_of(&store)).expect("read").len()
}

#[test]
fn gives_the_same_events_again_after_a_connection_drops_during_the_replay() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1, 2, 3], None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut first = agent(&base, &host);
    let seen = first.message();
    drop(first);

    let mut second = agent(&base, &host);
    let replayed = replay(&mut second);
    assert_eq!(replayed.len(), 3);
    assert_eq!(replayed[0].event_id, seen.event_id);
    assert_eq!(second.ack(&seen.event_id), Ok(()));
    drop(second);

    let mut third = agent(&base, &host);
    assert_eq!(ids(&replay(&mut third)), ids(&replayed)[1..]);
    drop(daemon);
}

#[test]
fn keeps_an_acknowledgement_whose_answer_was_never_read() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1], None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut first = agent(&base, &host);
    let event = first.message().event_id;
    first.write(
        format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ack\",\"params\":{{\"event_id\":\"{event}\"}}}}\n"
        )
        .as_bytes(),
    );
    drop(first);

    // Whether or not it was saved before the app left, saying it again settles it.
    let mut second = agent(&base, &host);
    assert_eq!(second.ack(&event), Ok(()));
    drop(second);
    drop(daemon);

    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut third = agent(&base, &host);
    assert_eq!(replay(&mut third), []);
    assert_eq!(third.ack(&event), Ok(()));
    drop(daemon);
}

#[test]
fn loses_no_event_in_1000_dropped_connections() {
    let (base, host) = admitted();
    let numbers: Vec<u16> = (1..=60).collect();
    leave(&base, ALEX, &numbers, None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut all = agent(&base, &host);
    let mut owed = ids(&replay(&mut all));
    drop(all);
    assert_eq!(owed.len(), 60);

    for round in 0..1_000_usize {
        let mut app = agent(&base, &host);
        let read: Vec<String> = (0..round % 4)
            .map_while(|_| match app.notification() {
                Notification::Message(message) => Some(message.event_id),
                _ => None,
            })
            .collect();
        assert_eq!(read, owed[..read.len()], "round {round}");
        // Now and then it takes one over before it drops.
        if round % 20 == 3 {
            let taken = owed.remove(read.len() - 1);
            assert_eq!(app.ack(&taken), Ok(()), "round {round}");
        }
    }

    let mut last = agent(&base, &host);
    assert_eq!(ids(&replay(&mut last)), owed);
    drop(daemon);
}

#[test]
fn holds_500_messages_for_an_app_and_replays_every_one() {
    let (base, host) = admitted();
    let numbers: Vec<u16> = (1..=500).collect();
    leave(&base, ALEX, &numbers, None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));

    let replayed = replay(&mut agent(&base, &host));

    let texts: Vec<String> = replayed.into_iter().map(|message| message.text).collect();
    let expected: Vec<String> = numbers.iter().map(ToString::to_string).collect();
    assert_eq!(texts, expected);
    drop(daemon);
}

#[test]
fn goes_on_with_one_app_while_another_reads_nothing_and_replays_all_to_it_later() {
    let (base, host) = admitted();
    let numbers: Vec<u16> = (1..=8).collect();
    leave(&base, ALEX, &numbers, None, 60_000);
    leave(&base, SAM, &[1, 2], None, 1);
    let limits = AppLimits {
        stall_time: Duration::from_millis(500),
        ..AppLimits::default()
    };
    let surroundings = surroundings(Arc::<FakeHost>::clone(&host));
    let daemon = RunningDaemon::start_within(&base, surroundings, limits);
    let mut stalled = agent(&base, &host);

    let mut terminal = introduced(&base.layout(), &host, TERMINAL, "terminal", None).0;
    assert_eq!(replay(&mut terminal).len(), 2);

    // It is taken again once the stalled connection has been given up.
    let mut again = agent(&base, &host);
    assert_eq!(replay(&mut again).len(), 8);
    assert!(stalled.is_closed());
    drop(daemon);
}

#[test]
fn releases_no_text_once_trust_is_gone() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1], None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let request = Request::Untrust {
        alias: "alex".to_owned(),
    };
    let (_client, answer) = asks(&base, &host, &request);
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");

    assert_eq!(replay(&mut agent(&base, &host)), []);
    drop(daemon);
}

/// Leaves no room to record one more suspension.
fn fill_suspensions(base: &Base) {
    let mut store = base.store();
    let numbers: Vec<u16> = (0..1_000).collect();
    for chunk in numbers.chunks(100) {
        store
            .write(Purpose::Completion, |transaction| {
                for number in chunk {
                    let mut other = [0xee; 16];
                    other[..2].copy_from_slice(&number.to_be_bytes());
                    let key = Store::suspension_key(FIRST_ACCOUNT, AccountId::from_bytes(other));
                    transaction.put_record(Collection::Suspensions, &key, &[5; 33])?;
                }
                Ok(())
            })
            .expect("saved");
    }
}

#[test]
fn releases_no_text_of_a_contact_whose_suspension_cannot_be_saved() {
    let mut receiving = Receiving::start(TWO_APPS);
    let _listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("written before the identity changed");
    receiving.stop();
    set(&receiving.host.caller, Caller::User(ROOT_USER));
    fill_suspensions(&receiving.base);
    receiving.restart();

    receiving.alex.change_identity();
    receiving
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    let envelope = receiving.alex.writes(&Written::text("and after it"));
    receiving.signal.send(&envelope);
    wait_until("the suspension to fail", || {
        !receiving.daemon().status().ready
    });
    let mut agent = receiving.connect(AGENT);
    agent.introduce("agent");

    assert_eq!(replay(&mut agent), []);
}

/// Fills the storage, the reserve included, down to where no record can take another page.
fn leave_no_page(base: &Base) {
    let mut store = base.store();
    store.set_budget(7_000_000).expect("a smaller budget");
    let mut key = 0_u32;
    for size in [200_000, 4_000, 100] {
        let value = vec![7; size];
        loop {
            let filler = [[0xff; 8].as_slice(), &key.to_be_bytes()].concat();
            let written = store.write(Purpose::Completion, |transaction| {
                transaction.put_record(Collection::ProtocolRecords, &filler, &value)
            });
            key += 1;
            if written == Err(StoreError::Full) {
                break;
            }
            written.expect("saved");
        }
    }
}

#[test]
fn keeps_everything_as_it_was_when_the_new_assignments_find_no_room() {
    let small = format!("data_budget_mb = 7\n{TWO_APPS}");
    let mut receiving = Receiving::start(&small);
    receiving.stop();
    // So many chats that their assignments need pages of their own.
    let contacts: Vec<(AccountId, String)> = (0..200_u16)
        .map(|number| {
            let mut id = [0xcc; 16];
            id[..2].copy_from_slice(&number.to_be_bytes());
            (AccountId::from_bytes(id), format!("c{number}"))
        })
        .collect();
    let approved: Vec<_> = contacts
        .iter()
        .map(|(account, name)| (*account, name.as_str(), an_identity()))
        .collect();
    approve(&receiving.base, &approved);
    leave_no_page(&receiving.base);
    receiving.restart();
    let chats: Vec<String> = contacts
        .iter()
        .map(|(_, name)| format!("\"{name}\""))
        .collect();
    let wanted = small.replace(r#"["sam"]"#, &format!("[\"sam\", {}]", chats.join(", ")));
    receiving.base.write_settings(&wanted);

    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});

    assert!(!matches!(reloaded, Answer::Ok { .. }), "{reloaded:?}");
    let (mut terminal, scope) = {
        let (client, hello) = introduced(
            &receiving.base.layout(),
            &receiving.host,
            TERMINAL,
            "terminal",
            None,
        );
        (client, hello.scope_id)
    };
    assert!(terminal.send(&scope, "c-1", "c0", "hi", "").is_err());
}

/// What only root is told of the daemon.
fn totals(receiving: &Receiving) -> Totals {
    let (_client, status) = asks(&receiving.base, &receiving.host, &Request::Status {});
    let Answer::Ok { result } = status else {
        panic!("refused: {status:?}");
    };
    let report = StatusReport::from_result(result).expect("a status");
    report.facts.totals.expect("root sees totals")
}

#[test]
fn keeps_the_settings_in_force_when_the_assignments_cannot_be_saved() {
    let small = format!("data_budget_mb = 7\n{TWO_APPS}");
    let mut receiving = Receiving::start(&small);
    receiving.stop();
    {
        let mut store = receiving.base.store();
        let link = link_of(&store);
        // As many records as there may be, none of them this link's, so none can be added.
        store
            .write(Purpose::Completion, |transaction| {
                transaction.delete_record(Collection::Routes, &link.key(&[]))?;
                transaction.put_record(Collection::Routes, &[0xff; 9], &[0])?;
                transaction.put_record(Collection::Routes, &[0xff; 10], &[0])
            })
            .expect("saved");
    }
    receiving.restart();
    receiving
        .base
        .write_settings(&small.replace("mb = 7", "mb = 8"));

    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});

    assert!(!matches!(reloaded, Answer::Ok { .. }), "{reloaded:?}");
    let storage = totals(&receiving).storage.expect("readable");
    assert_eq!(storage.budget_bytes, 7_000_000);
}

#[test]
fn puts_saved_assignments_in_force_although_clearing_up_after_them_fails() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.stop();
    {
        let mut store = receiving.base.store();
        let link = link_of(&store);
        // A result that cannot be read, which clearing up after a change comes upon.
        store
            .write(Purpose::Completion, |transaction| {
                transaction.put_record(Collection::AppResults, &link.key(&[0; 8]), b"?")
            })
            .expect("saved");
    }
    receiving.restart();
    receiving.base.write_settings(
        &TWO_APPS
            .replace(r#"["sam"]"#, "[]")
            .replace(r#"["alex"]"#, r#"["alex", "sam"]"#),
    );

    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});

    assert!(matches!(reloaded, Answer::Ok { .. }), "{reloaded:?}");
    assert_eq!(
        totals(&receiving).apps.keys().collect::<Vec<_>>(),
        ["agent", "terminal"]
    );
}

#[test]
fn removes_an_app_with_waiting_events_only_once_the_administrator_agrees() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1, 2], None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    base.write_settings(TERMINAL_ALONE);
    let lost = Removal {
        apps: vec![RemovedApp {
            app: "agent".to_owned(),
            waiting_events: 2,
        }],
    };

    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(removal_of(&question), lost);
    let answer = decide(client, &question, false);
    assert!(matches!(answer, Answer::Refused { .. }), "{answer:?}");
    // The settings in force stay, and so does what waits.
    assert_eq!(replay(&mut agent(&base, &host)).len(), 2);

    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(decide(client, &question, true), discarding(2));

    let mut gone = App::connect(&base.layout(), &host, AGENT);
    assert!(gone.hello("agent").is_none());
    drop(daemon);
    assert_eq!(waiting(&base), 0);
}

#[test]
fn asks_again_when_more_waits_than_was_shown() {
    let mut receiving = Receiving::start(TWO_APPS);
    let _listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("one");
    let base_settings = TERMINAL_ALONE;
    receiving.base.write_settings(base_settings);
    let (client, question) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert_eq!(removal_of(&question).apps[0].waiting_events, 1);

    // The settings in force still have the agent, so this is taken in.
    receiving.alex_writes("two");
    let answer = decide(client, &question, true);

    assert!(matches!(answer, Answer::Refused { .. }), "{answer:?}");
    receiving.stop();
    assert_eq!(waiting(&receiving.base), 2);
}

#[test]
fn removes_an_app_with_nothing_waiting_without_asking() {
    let (base, host) = admitted();
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    base.write_settings(TERMINAL_ALONE);

    let (_client, answer) = asks(&base, &host, &Request::Reload {});

    assert_eq!(answer, Answer::done());
    drop(daemon);
}

#[test]
fn keeps_the_events_of_an_app_that_was_removed_while_the_daemon_was_stopped() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1], None, 1);
    base.write_settings(TERMINAL_ALONE);
    drop(RunningDaemon::start(&base, Arc::clone(&host)));
    assert_eq!(waiting(&base), 1, "a start discards nothing");

    // Put back, it has what waited.
    base.write_settings(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    assert_eq!(replay(&mut agent(&base, &host)).len(), 1);
    drop(daemon);

    // Left out again, a reload asks about it.
    base.write_settings(TERMINAL_ALONE);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(removal_of(&question).apps[0].waiting_events, 1);
    assert_eq!(decide(client, &question, true), discarding(1));
    drop(daemon);
    assert_eq!(waiting(&base), 0);
}

#[test]
fn keeps_what_waits_when_a_removed_apps_chat_was_given_to_another() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1], None, 1);
    base.write_settings(TERMINAL_TAKES_ALEX);
    drop(RunningDaemon::start(&base, Arc::clone(&host)));
    assert_eq!(waiting(&base), 1, "a start discards nothing");

    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut terminal = introduced(&base.layout(), &host, TERMINAL, "terminal", None).0;
    assert_eq!(replay(&mut terminal), [], "not the new owner's yet");
    drop(terminal);

    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(removal_of(&question).apps[0].waiting_events, 1);
    assert_eq!(decide(client, &question, true), discarding(1));
    drop(daemon);
    let store = base.store();
    let assigned = store.routes(link_of(&store)).expect("read");
    let owner = assigned.assignment_of(ALEX.into()).expect("assigned");
    assert_eq!(owner.app.as_str(), "terminal");
}

#[test]
fn gives_an_account_made_anew_nothing_of_the_one_before_it() {
    let (base, host) = admitted();
    leave(&base, ALEX, &[1], None, 1);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let old = replay(&mut agent(&base, &host)).remove(0).event_id;

    // The same name and user ID, and another account behind them.
    let identity = AccountIdentity::from_bytes([0x77; 16]);
    host.identities
        .lock()
        .expect("unpoisoned")
        .insert(AGENT, Some(identity));
    let (client, question) = asks(&base, &host, &Request::Reload {});
    assert_eq!(removal_of(&question).apps[0].waiting_events, 1);
    assert_eq!(decide(client, &question, true), discarding(1));

    let mut new = agent(&base, &host);
    assert_eq!(replay(&mut new), []);
    assert_eq!(new.ack(&old), Err("unknown_event"));
    drop(daemon);
}

/// The same name and user ID, and another account behind them.
fn make_anew(host: &FakeHost, user_id: u32) {
    let identity = AccountIdentity::from_bytes([0x77; 16]);
    let mut identities = host.identities.lock().expect("unpoisoned");
    identities.insert(user_id, Some(identity));
}

#[test]
fn gives_and_takes_nothing_over_a_connection_of_an_account_made_anew() {
    let mut receiving = Receiving::start(TWO_APPS);
    let mut agent = receiving.connect(AGENT);
    agent.introduce("agent");
    agent.replayed();
    let mut terminal = receiving.connect(TERMINAL);
    terminal.introduce("terminal");
    terminal.replayed();

    make_anew(&receiving.host, AGENT);
    receiving.alex_writes("for the account that is gone");
    assert_eq!(agent.next(), None);

    make_anew(&receiving.host, TERMINAL);
    let health = r#"{"jsonrpc":"2.0","id":2,"method":"health","params":{}}"#;
    assert_eq!(terminal.ask(health), None);
}

#[test]
fn keeps_nothing_owed_or_remembered_after_a_relink() {
    let mut receiving = Receiving::start(TWO_APPS);
    let listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("one");
    receiving.alex_writes("two");
    drop(listener);
    let mut app = receiving.introduced(AGENT, "agent", None);
    let before = replay(&mut app);
    assert_eq!(app.ack(&before[0].event_id), Ok(()));
    drop(app);
    receiving.stop();

    link_to(&receiving.base, &receiving.signal);
    receiving.restart();

    let mut app = receiving.introduced(AGENT, "agent", None);
    assert_eq!(replay(&mut app), []);
    for message in &before {
        assert_eq!(app.ack(&message.event_id), Err("unknown_event"));
    }
}

#[test]
fn judges_the_delay_anew_each_time_and_leaves_the_times_as_they_were() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    let _listener = receiving.introduced(AGENT, "agent", None);
    receiving.alex_writes("fresh");
    receiving.stop();
    let now = SystemTime::now();
    let ago = |minutes| now.checked_sub(Duration::from_mins(minutes));
    let over = ago(6).expect("after 1970");
    leave(&receiving.base, ALEX, &[1], ago(4), 1);
    leave(&receiving.base, ALEX, &[2], Some(over), 1);
    leave(&receiving.base, ALEX, &[3], None, 1);
    leave(
        &receiving.base,
        ALEX,
        &[4],
        now.checked_add(Duration::from_mins(6)),
        1,
    );
    receiving.restart();
    set(&receiving.host.caller, Caller::User(ROOT_USER));
    wait_until("the time to agree with Signal", || {
        receiving.signal.is_connected()
            && !receiving
                .daemon()
                .status()
                .warnings
                .iter()
                .any(|warning| warning.contains("clock"))
    });
    let delayed = |messages: &[MessageNotice]| -> Vec<bool> {
        messages.iter().map(|message| message.delayed).collect()
    };

    let before = replay(&mut receiving.introduced(AGENT, "agent", None));
    assert_eq!(delayed(&before), [false, false, true, true, true]);
    clock.move_on(Duration::from_mins(2));
    let after = replay(&mut receiving.introduced(AGENT, "agent", None));

    assert_eq!(delayed(&after), [false, true, true, true, true]);
    for (old, new) in before.iter().zip(&after) {
        assert_eq!(old.event_id, new.event_id);
        assert_eq!(old.sent_at_ms, new.sent_at_ms);
        assert_eq!(old.received_at_ms, new.received_at_ms);
    }
}

const SHARED: &str = r#"
[apps.agent]
user_id = 502
chats = ["sam", "alex"]

[apps.terminal]
user_id = 503
chats = ["alex", "sam"]
"#;

#[test]
fn shared_chats_reach_both_listeners_and_acknowledgements_are_independent() {
    let mut receiving = Receiving::start(SHARED);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    assert_eq!(terminal.replayed(), Vec::<String>::new());
    for text in ["from Sam", "from Alex"] {
        if text == "from Sam" {
            receiving.sam_writes(text);
        } else {
            receiving.alex_writes(text);
        }
        let first = agent.message();
        let second = terminal.message();
        assert_eq!(first.text, text);
        assert_eq!(second.text, text);
        assert_ne!(first.event_id, second.event_id);
        assert_eq!(terminal.ack(&first.event_id), Err("unknown_event"));
        assert_eq!(terminal.ack(&second.event_id), Ok(()));
    }
    drop((agent, terminal));
    receiving.stop();
    receiving.restart();
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(agent.replayed(), ["from Sam", "from Alex"]);
    assert_eq!(terminal.replayed(), Vec::<String>::new());
}

#[test]
fn shared_chats_skip_offline_apps_and_listeners_for_another_chat() {
    let mut receiving = Receiving::start(SHARED);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.replayed(), Vec::<String>::new());
    receiving.sam_writes("agent alone");
    assert_eq!(agent.message().text, "agent alone");
    let mut terminal = receiving.introduced(TERMINAL, "terminal", Some("alex"));
    assert_eq!(terminal.replayed(), Vec::<String>::new());
    receiving.sam_writes("only listening for Alex");
    assert_eq!(agent.message().text, "only listening for Alex");
    drop(terminal);
    let mut all = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(all.replayed(), Vec::<String>::new());
}

#[test]
fn counts_one_discard_per_message_when_nobody_listens() {
    for settings in [TWO_APPS, SHARED] {
        let mut receiving = Receiving::start(settings);
        receiving.sam_writes("nobody listening");
        let queue = totals(&receiving).queue.expect("queue");
        assert_eq!(queue.waiting_events, 0);
        assert_eq!(queue.discarded.get("no_listener"), Some(&1));
        assert_eq!(
            receiving.introduced(TERMINAL, "terminal", None).replayed(),
            Vec::<String>::new()
        );
    }
}

#[test]
fn removing_one_live_assignment_leaves_the_others_work_alone() {
    let mut receiving = Receiving::start(SHARED);
    let mut agent = receiving.introduced(AGENT, "agent", None);
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    agent.replayed();
    terminal.replayed();
    receiving.alex_writes("before reload");
    let old = agent.message();
    assert_eq!(terminal.message().text, old.text);
    receiving.base.write_settings(TWO_APPS);
    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert_eq!(answer, discarding(1));
    drop((agent, terminal));
    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.message().event_id, old.event_id);
    assert_eq!(agent.ack(&old.event_id), Ok(()));
    let mut terminal = receiving.introduced(TERMINAL, "terminal", None);
    assert_eq!(terminal.replayed(), Vec::<String>::new());
}
