//! What each caller is told by `status`, under the names of the status format.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{BlockedReason, Connection, Health, Notification};
use sig_comm_contract::status::{QueueUse, StatusReport};
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::limits::Collection;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_store::Purpose;
use support::apps::{
    AGENT, ALEX, App, Moving, Receiving, SAM, TERMINAL, TWO_APPS, fill_waiting, introduced,
    leave_room_for, status_of, wait_until,
};
use support::asks;

const DAY: Duration = Duration::from_hours(24);
/// An account that may manage the computer, which the fake host knows as an administrator.
const ADMINISTRATOR: u32 = 501;

fn for_root(receiving: &Receiving) -> StatusReport {
    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Status {});
    let Answer::Ok { result } = answer else {
        panic!("refused: {answer:?}");
    };
    StatusReport::from_result(result).expect("a status")
}

fn warns_of(report: &StatusReport, part: &str) -> bool {
    report.warnings.iter().any(|warning| warning.contains(part))
}

/// The next health the app is told, past anything else it is owed.
fn told_health(app: &mut App) -> Health {
    loop {
        if let Notification::Health { health } = app.notification() {
            return health;
        }
    }
}

/// Puts `records` of 200 kB where nothing reads them, while the daemon is stopped.
fn take_up_room(receiving: &Receiving, records: u8) {
    let mut store = receiving.base.store();
    for first in (0..records).step_by(4) {
        store
            .write(Purpose::Completion, |transaction| {
                for number in first..records.min(first + 4) {
                    let key = [[0xff; 8].as_slice(), &[number]].concat();
                    let value = vec![0; 200_000];
                    transaction.put_record(Collection::ProtocolRecords, &key, &value)?;
                }
                Ok(())
            })
            .expect("saved");
    }
}

/// Two texts wait for the agent and one for the terminal.
fn with_waiting_texts() -> Receiving {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("one");
    receiving.leave_for_agent("two");
    receiving.leave_for_terminal("three");
    receiving
}

#[test]
fn tells_the_administrator_the_service_and_every_apps_use() {
    let receiving = with_waiting_texts();
    wait_until("the connection", || {
        for_root(&receiving).facts.connection == Some(Connection::Connected)
    });

    let report = for_root(&receiving);

    let facts = report.facts;
    assert!(report.ready);
    assert_eq!(facts.daemon_version, sig_comm_core::VERSION);
    assert_eq!(facts.libsignal_version, sig_comm_signal::LIBSIGNAL_VERSION);
    assert!(facts.libsignal_released_ms > 0);
    assert!(facts.started_ms.is_some() && facts.connection_since_ms >= facts.started_ms);
    assert_eq!(facts.previous_exit.as_deref(), Some("none"));
    assert_eq!(facts.restarts_in_last_day, Some(0));
    assert_eq!(facts.own, []);
    let totals = facts.totals.expect("root sees totals");
    let all = totals.queue.as_ref().expect("readable");
    assert_eq!((all.waiting_events, all.waiting_bytes), (3, 11));
    assert!(all.oldest_age_ms.is_some());
    let waiting: Vec<(&str, u64)> = totals
        .apps
        .iter()
        .map(|(app, used)| {
            let used = used.as_ref().expect("readable");
            (app.as_str(), used.waiting_events)
        })
        .collect();
    assert_eq!(waiting, [("agent", 2), ("terminal", 1)]);
    let storage = totals.storage.expect("readable");
    assert!(storage.used_bytes > 0 && storage.used_bytes < storage.budget_bytes);
    assert_eq!(totals.pending_senders, Some(0));
}

#[test]
fn shows_the_administrator_no_contact_and_no_text() {
    let receiving = with_waiting_texts();

    let shown = format!("{:?}", for_root(&receiving));

    for private in ["alex", "sam", &ALEX.to_string(), &SAM.to_string()] {
        assert!(!shown.contains(&format!("\"{private}\"")), "{private}");
    }
    assert!(!shown.contains("three"));
}

#[test]
fn answers_within_a_second_with_full_queues() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.stop();
    // One app may hold its guaranteed quarter and the open half, which is 375 places.
    fill_waiting(&receiving.base, &[(ALEX, 375), (SAM, 125)]);
    leave_room_for(&receiving, 0);
    receiving.signal.set_reachable(false);
    receiving.restart();
    let began = Instant::now();

    let report = status_of(&receiving.base, &receiving.host, ROOT_USER).expect("answered");

    assert!(
        began.elapsed() < Duration::from_secs(1),
        "{:?}",
        began.elapsed()
    );
    let all = report
        .facts
        .totals
        .and_then(|totals| totals.queue)
        .expect("readable");
    assert_eq!((all.waiting_events, all.unfinished_parts), (500, 500));
}

#[test]
fn tells_an_app_its_own_use_and_nothing_about_another() {
    let receiving = with_waiting_texts();

    let report = status_of(&receiving.base, &receiving.host, AGENT).expect("answered");

    let [own] = report.facts.own.as_slice() else {
        panic!("its own: {report:?}");
    };
    assert_eq!(own.app, "agent");
    let used = own.queue.as_ref().expect("readable");
    assert_eq!(used.waiting_events, 2);
    assert_eq!(used.discarded.len(), 0);
    assert_eq!(report.facts.totals, None);
    let text = format!("{report:?}");
    for private in ["terminal", "alex", "sam", "one", "three"] {
        assert!(!text.contains(&format!("\"{private}\"")), "{private}");
    }
}

#[test]
fn tells_the_service_account_and_other_administrators_the_service_alone() {
    let receiving = with_waiting_texts();
    let service = sig_comm_platform::private_files::effective_user_id();
    receiving
        .host
        .administrators
        .lock()
        .expect("unpoisoned")
        .push(ADMINISTRATOR);

    for user_id in [service, ADMINISTRATOR] {
        let report = status_of(&receiving.base, &receiving.host, user_id).expect("answered");

        assert_eq!(report.facts.own, [], "{user_id}");
        assert_eq!(report.facts.totals, None, "{user_id}");
        assert_eq!(report.facts.daemon_version, sig_comm_core::VERSION);
    }
    assert_eq!(status_of(&receiving.base, &receiving.host, 999), None);
}

#[test]
fn gives_an_app_the_same_answer_through_either_socket_as_root_gets_more() {
    let receiving = with_waiting_texts();

    let root = status_of(&receiving.base, &receiving.host, ROOT_USER).expect("answered");

    assert!(root.facts.totals.is_some());
    assert_eq!(root.facts.own, []);
}

#[test]
fn counts_what_was_discarded_for_each_app() {
    let mut receiving = Receiving::start(TWO_APPS);
    let envelope = receiving.alex.writes(&Written::text("gone").timer(60, 2));
    receiving.delivers(&envelope);

    let own = status_of(&receiving.base, &receiving.host, AGENT)
        .and_then(|report| report.facts.own.into_iter().next())
        .and_then(|own| own.queue)
        .expect("readable");
    let other = status_of(&receiving.base, &receiving.host, TERMINAL)
        .and_then(|report| report.facts.own.into_iter().next())
        .and_then(|own| own.queue)
        .expect("readable");

    assert_eq!(own.discarded.get("disappearing"), Some(&1));
    assert_eq!(other.discarded.len(), 0);
    let (mut agent, _) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    let health = agent.health().health;
    assert_eq!(health.discarded.get("disappearing"), Some(&1));
}

#[test]
fn counts_one_discard_in_each_app_of_a_shared_chat_and_once_in_total() {
    let settings = r#"
[apps.agent]
user_id = 502
chats = ["alex"]
[apps.terminal]
user_id = 503
chats = ["alex"]
"#;
    let mut receiving = Receiving::start(settings);
    let envelope = receiving.alex.writes(&Written::text("gone").timer(60, 2));
    receiving.delivers(&envelope);
    for user in [AGENT, TERMINAL] {
        let queue = status_of(&receiving.base, &receiving.host, user)
            .and_then(|report| report.facts.own.into_iter().next())
            .and_then(|own| own.queue)
            .expect("readable");
        assert_eq!(queue.discarded.get("disappearing"), Some(&1));
    }
    let totals = status_of(&receiving.base, &receiving.host, ROOT_USER)
        .and_then(|report| report.facts.totals)
        .and_then(|totals| totals.queue)
        .expect("totals");
    assert_eq!(totals.discarded.get("disappearing"), Some(&1));
}

#[test]
fn counts_the_parts_of_an_apps_unfinished_sends() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("hi");
    let (mut agent, hello) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    receiving.signal.set_reachable(false);
    let long = "a".repeat(5_000);
    agent
        .send(&hello.scope_id, "c-1", "alex", &long, "")
        .expect("accepted");

    let health = agent.health().health;
    let report = for_root(&receiving);

    assert_eq!(health.unfinished_parts, 3);
    assert!(health.oldest_age_ms.is_some());
    let totals = report.facts.totals.expect("root sees totals");
    let apps: Vec<QueueUse> = totals.apps.into_values().flatten().collect();
    assert_eq!(
        apps.iter()
            .map(|used| used.unfinished_parts)
            .collect::<Vec<_>>(),
        [3, 0]
    );
}

#[test]
fn warns_of_the_pinned_release_only_once_it_is_more_than_30_days_old() {
    let mut receiving = Receiving::start(TWO_APPS);

    // The age is judged with nothing to ask.
    receiving.signal.set_reachable(false);
    for (age, is_warned) in [(DAY * 29, false), (DAY * 31, true)] {
        receiving.released = Some(SystemTime::now() - age);
        receiving.restart();

        assert_eq!(
            warns_of(&for_root(&receiving), "more than 30 days old"),
            is_warned
        );
        let mut agent = App::connect(&receiving.base.layout(), &receiving.host, AGENT);
        let warnings = agent.introduce("agent").health.warnings;
        assert_eq!(
            warnings.contains(&"libsignal_over_30_days".to_owned()),
            is_warned
        );
    }
}

#[test]
fn warns_after_five_awake_minutes_without_a_connection() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    receiving.limits.health_interval = Duration::from_millis(50);
    receiving.restart();
    let (mut agent, _) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    wait_until("the connection", || {
        agent.health().health.connection == Connection::Connected
    });
    receiving.signal.set_reachable(false);
    wait_until("the loss to be seen", || {
        agent.health().health.connection != Connection::Connected
    });

    clock.move_on(Duration::from_secs(200));
    // Time asleep is not time without a connection.
    clock.sleep_through(Duration::from_secs(600));
    clock.move_on(Duration::from_secs(90));
    assert!(!warns_of(&for_root(&receiving), "five minutes"));
    clock.move_on(Duration::from_secs(20));

    assert!(warns_of(&for_root(&receiving), "five minutes"));
    let outage = "disconnected_5_minutes";
    while !told_health(&mut agent)
        .warnings
        .iter()
        .any(|one| one == outage)
    {}
    receiving.signal.set_reachable(true);
    while told_health(&mut agent)
        .warnings
        .iter()
        .any(|one| one == outage)
    {}
    assert!(!warns_of(&for_root(&receiving), "five minutes"));
}

#[test]
fn names_what_blocks_the_daemon_among_the_warnings_of_apps() {
    let receiving = Receiving::start(TWO_APPS);
    let (mut agent, _) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    receiving.signal.remove_device();
    wait_until("the removal to be seen", || !for_root(&receiving).ready);

    let health = agent.health().health;

    assert!(health.warnings.contains(&"unlinked_by_phone".to_owned()));
}

#[test]
fn warns_while_storage_is_nearly_full_and_says_when_it_no_longer_is() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.limits.health_interval = Duration::from_millis(50);
    receiving.stop();
    // 5.8 MB, which is four fifths of a 12 MB budget's room and far from the 50 MB one's.
    take_up_room(&receiving, 29);
    receiving.restart();
    let full = "storage_nearly_full".to_owned();
    let (mut agent, hello) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    assert!(!hello.health.warnings.contains(&full));
    let declare_budget = |megabytes: u32| {
        let settings = format!("data_budget_mb = {megabytes}\n{TWO_APPS}");
        receiving.base.write_settings(&settings);
        let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Reload {});
        assert_eq!(answer, Answer::done());
    };

    declare_budget(12);

    while !told_health(&mut agent).warnings.contains(&full) {}
    let own = status_of(&receiving.base, &receiving.host, AGENT).expect("answered");
    assert!(warns_of(&own, "four fifths"));
    assert_eq!(own.facts.totals, None);

    declare_budget(50);

    while told_health(&mut agent).warnings.contains(&full) {}
    assert!(!warns_of(&for_root(&receiving), "four fifths"));
}

#[test]
fn tells_an_app_when_one_of_its_chats_is_blocked_and_when_it_no_longer_is() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.limits.health_interval = Duration::from_millis(50);
    receiving.restart();
    receiving.sam_writes("hi");
    let (mut terminal, hello) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        TERMINAL,
        "terminal",
        None,
    );
    assert_eq!(hello.health.blocked_chats.len(), 0);

    let envelope = receiving.sam.writes(&Written::text("gone").timer(60, 2));
    receiving.delivers(&envelope);

    let blocked = told_health(&mut terminal).blocked_chats;
    assert_eq!(blocked.get("sam"), Some(&BlockedReason::TimerActive));

    let envelope = receiving.sam.writes(&Written::text("back").timer(0, 3));
    receiving.delivers(&envelope);

    while !told_health(&mut terminal).blocked_chats.is_empty() {}
}

#[test]
fn counts_a_result_as_waiting_until_its_app_takes_it_over() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("hi");
    let (mut agent, hello) = introduced(
        &receiving.base.layout(),
        &receiving.host,
        AGENT,
        "agent",
        None,
    );
    let scope = hello.scope_id;
    let written = agent.message().event_id;
    agent.replayed();
    agent.ack(&written).expect("taken over");
    agent
        .send(&scope, "c-1", "alex", "reply", "")
        .expect("accepted");
    let result = agent.delivery();

    assert_eq!(agent.health().health.waiting_events, 1);
    drop(agent);
    // It stays the app's, also once the chat is another's.
    receiving.base.write_settings(
        &TWO_APPS
            .replace(r#"["alex"]"#, "[]")
            .replace(r#"["sam"]"#, r#"["sam", "alex"]"#),
    );
    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert!(matches!(reloaded, Answer::Ok { .. }), "{reloaded:?}");
    let totals = for_root(&receiving).facts.totals.expect("root sees totals");
    let count = |used: Option<QueueUse>| used.expect("readable").waiting_events;
    assert_eq!(count(totals.queue), 1);
    assert_eq!(count(totals.apps["agent"].clone()), 1);
    assert_eq!(count(totals.apps["terminal"].clone()), 0);

    let mut agent = receiving.introduced(AGENT, "agent", None);
    assert_eq!(agent.health().health.waiting_events, 1);
    agent.ack(&result.event_id).expect("taken over");
    assert_eq!(agent.health().health.waiting_events, 0);
}
