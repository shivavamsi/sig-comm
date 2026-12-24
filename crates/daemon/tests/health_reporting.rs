//! How apps learn that the service has changed, and what is kept about the daemon's runs.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{Connection, Health, Notification};
use sig_comm_contract::status::{Facts, StatusReport};
use sig_comm_core::limits::Collection;
use sig_comm_core::run_history::{Run, RunHistory};
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_store::Purpose;
use support::apps::{AGENT, App, Receiving, TERMINAL, TWO_APPS, introduced, wait_until};
use support::asks;

const SHORT: Duration = Duration::from_millis(300);

fn facts(receiving: &Receiving) -> Facts {
    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Status {});
    let Answer::Ok { result } = answer else {
        panic!("refused: {answer:?}");
    };
    StatusReport::from_result(result).expect("a status").facts
}

/// A daemon that tells apps of changes `interval` apart, once it is connected.
fn connected_daemon(interval: Duration) -> Receiving {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.limits.health_interval = interval;
    receiving.restart();
    wait_until("the connection", || {
        facts(&receiving).connection == Some(Connection::Connected)
    });
    receiving
}

fn app_of(receiving: &Receiving, user_id: u32, name: &str) -> App {
    let layout = receiving.base.layout();
    let (mut app, _) = introduced(&layout, &receiving.host, user_id, name, None);
    assert_eq!(app.notification(), Notification::ReplayEnd {});
    app
}

fn told_health(app: &mut App) -> Health {
    match app.notification() {
        Notification::Health { health } => health,
        other => panic!("not health: {other:?}"),
    }
}

#[test]
fn tells_a_connected_app_when_the_service_degrades_and_recovers() {
    let receiving = connected_daemon(SHORT);
    let mut agent = app_of(&receiving, AGENT, "agent");

    receiving.signal.set_reachable(false);
    assert_ne!(told_health(&mut agent).connection, Connection::Connected);
    receiving.signal.set_reachable(true);

    while told_health(&mut agent).connection != Connection::Connected {}
}

#[test]
fn says_nothing_more_while_nothing_has_changed() {
    let receiving = connected_daemon(Duration::from_millis(50));
    let mut agent = app_of(&receiving, AGENT, "agent");

    std::thread::sleep(Duration::from_millis(500));

    // A request is answered with no health before it.
    agent.write(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"health\"}\n");
    let line = agent.next_bytes().expect("an answer");
    let line = String::from_utf8(line).expect("text");
    assert!(line.contains("\"id\":9"), "{line}");
}

#[test]
fn keeps_only_the_newest_state_and_tells_it_no_more_often_than_allowed() {
    assert_eq!(AppLimits::default().health_interval, Duration::from_secs(5));
    let interval = Duration::from_secs(1);
    let receiving = connected_daemon(interval);
    let mut reading = app_of(&receiving, AGENT, "agent");
    // This one reads nothing until the end.
    let mut stalled = app_of(&receiving, TERMINAL, "terminal");
    let began = Instant::now();
    for _ in 0..500 {
        receiving.signal.set_reachable(false);
        receiving.signal.set_reachable(true);
        std::thread::sleep(Duration::from_millis(4));
    }
    receiving.signal.set_reachable(false);

    let mut told = 1;
    while told_health(&mut reading).connection == Connection::Connected {
        told += 1;
    }
    let allowed = began.elapsed().as_secs() + 2;
    assert!(told <= allowed, "{told} in {:?}", began.elapsed());
    let mut waiting = 1;
    while told_health(&mut stalled).connection == Connection::Connected {
        waiting += 1;
    }
    assert!(waiting <= allowed, "{waiting} were kept for it");
}

#[test]
fn counts_restarts_and_tells_how_the_run_before_ended() {
    let mut receiving = Receiving::start(TWO_APPS);
    assert_eq!(facts(&receiving).previous_exit.as_deref(), Some("none"));

    receiving.restart();

    let after = facts(&receiving);
    assert_eq!(after.previous_exit.as_deref(), Some("stopped"));
    assert_eq!(after.restarts_in_last_day, Some(1));

    // As a crash or a forced stop would leave it: the newest run has no end.
    receiving.stop();
    let mut store = receiving.base.store();
    let kept = store.run_history().expect("read");
    let mut runs = kept.runs().to_vec();
    runs.last_mut().expect("a run").stopped = None;
    store
        .save_run_history(&RunHistory::restored(runs, kept.evicted_start()))
        .expect("saved");
    drop(store);
    receiving.restart();

    let after = facts(&receiving);
    assert_eq!(after.previous_exit.as_deref(), Some("unknown"));
    assert_eq!(after.restarts_in_last_day, Some(2));
}

#[test]
fn does_not_know_the_count_while_a_start_of_the_last_day_is_forgotten() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.stop();
    let mut store = receiving.base.store();
    let recent = SystemTime::now() - Duration::from_hours(1);
    let run = Run {
        started: recent,
        stopped: Some(recent),
    };
    store
        .save_run_history(&RunHistory::restored(vec![run; 100], Some(recent)))
        .expect("saved");
    drop(store);

    receiving.restart();

    let after = facts(&receiving);
    assert_eq!(after.restarts_in_last_day, None);
    assert_eq!(after.previous_exit.as_deref(), Some("stopped"));
}

#[test]
fn says_that_a_damaged_history_is_unknown_and_goes_on() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.stop();
    let mut store = receiving.base.store();
    store
        .write(Purpose::Completion, |transaction| {
            transaction.put_record(Collection::RunHistory, b"", &[9, 9, 9])
        })
        .expect("saved");
    drop(store);

    receiving.restart();

    let after = facts(&receiving);
    assert_eq!(after.previous_exit.as_deref(), Some("unknown"));
    assert_eq!(after.restarts_in_last_day, None);
    receiving.alex_writes("still working");
}
