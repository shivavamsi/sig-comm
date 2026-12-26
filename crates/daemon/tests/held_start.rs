//! A daemon an upgrade has asked to wait: it can be asked about, and takes no message and no app
//! until it is allowed to.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::status::ReadinessReport;
use sig_comm_core::health::Warnings;
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_daemon::held_start::is_marked;
use sig_comm_daemon::serve::Surroundings;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::SimulatedSignal;
use support::{Base, FakeHost, RunningDaemon};

const FORTY_DAYS: Duration = Duration::from_hours(40 * 24);

fn until(what: &str, condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(10), "never: {what}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn start(base: &Base, host: &Arc<FakeHost>, signal: &SimulatedSignal) -> RunningDaemon {
    let surroundings = Surroundings {
        signal: signal.clone(),
        host: Arc::clone(host) as _,
        clock: Arc::new(SystemClock::new()),
    };
    let mut warnings = Warnings::default();
    // Old enough for a warning, which must not set anything off.
    warnings.record_release(SystemTime::now() - FORTY_DAYS);
    RunningDaemon::start_warned(base, surroundings, AppLimits::default(), warnings)
}

fn readiness(daemon: &RunningDaemon) -> ReadinessReport {
    match daemon.ask(Request::Readiness {}) {
        Ok(Answer::Ok { result }) => ReadinessReport::from_result(result).expect("readiness"),
        other => panic!("no readiness: {other:?}"),
    }
}

fn refusal(daemon: &RunningDaemon, request: Request) -> String {
    match daemon.ask(request) {
        Ok(Answer::Refused { next_step, .. }) => next_step,
        other => panic!("not refused: {other:?}"),
    }
}

fn tells_that_it_waits(daemon: &RunningDaemon) {
    let status = daemon.status();
    assert!(!status.ready);
    assert!(
        status
            .blocked
            .iter()
            .any(|problem| problem.next_step.contains("sig-comm upgrade --recover")),
        "{status:?}"
    );
    assert!(!status.warnings.is_empty(), "{status:?}");
    assert_eq!(readiness(daemon).blocked, ["upgrade_held"]);
    assert_eq!(readiness(daemon).version, sig_comm_core::VERSION);
}

/// A return to the old version would undo a change without a word.
fn refuses_every_change(daemon: &RunningDaemon) {
    for request in [
        Request::Reload {},
        Request::Link {},
        Request::TrustContact {
            account_id: "5b0c9a52-0000-4000-8000-000000000001".to_owned(),
            alias: "alex".to_owned(),
        },
        Request::Untrust {
            alias: "alex".to_owned(),
        },
        Request::Verify {
            alias: "alex".to_owned(),
        },
        // Changes nothing, but asks Signal, which a held daemon keeps away from.
        Request::InspectPending {
            account_id: "5b0c9a52-0000-4000-8000-000000000001".to_owned(),
        },
        Request::EnableTraffic {},
    ] {
        let next_step = refusal(daemon, request.clone());
        assert!(
            next_step.contains("upgrade --recover"),
            "{request:?}: {next_step}"
        );
    }
    for request in [Request::Pending {}, Request::List {}] {
        let answer = daemon.ask(request).expect("answered");
        assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    }
}

#[test]
fn takes_no_message_or_app_until_the_marker_is_gone_and_traffic_is_allowed() {
    let base = Base::new();
    base.write_settings("");
    base.link();
    fs::write(base.layout().hold_marker(), "").expect("marked");
    let host = Arc::new(FakeHost::default());
    let signal = SimulatedSignal::new(SystemTime::now);
    signal.send(b"waiting at Signal");

    // Twice, because macOS may start the daemon again while the upgrade is under way.
    for _ in 0..2 {
        let daemon = start(&base, &host, &signal);
        tells_that_it_waits(&daemon);
        refuses_every_change(&daemon);
        // Long enough for a connection that should not be made.
        thread::sleep(Duration::from_millis(300));
        assert_eq!(signal.attempts().len(), 0);
        assert_eq!(signal.acknowledged(), 0);
        assert!(!base.layout().app_socket().exists());
        assert!(!base.layout().status_socket().exists());
    }

    let daemon = start(&base, &host, &signal);
    fs::remove_file(base.layout().hold_marker()).expect("allowed");
    // Removing the marker is not enough on its own.
    thread::sleep(Duration::from_millis(300));
    assert_eq!(signal.attempts().len(), 0);

    assert_eq!(daemon.ask(Request::EnableTraffic {}), Ok(Answer::done()));
    until("the message is taken", || signal.acknowledged() == 1);
    assert!(base.layout().app_socket().exists());
    assert!(base.layout().status_socket().exists());
    assert!(daemon.status().ready, "{:?}", daemon.status());
    assert_eq!(readiness(&daemon).blocked, Vec::<String>::new());
    // Asking again changes nothing.
    assert_eq!(daemon.ask(Request::EnableTraffic {}), Ok(Answer::done()));
}

#[test]
fn counts_a_marker_that_cannot_be_checked_as_there() {
    let base = Base::new();
    let marker = base.layout().hold_marker();
    assert!(!is_marked(&marker));
    // A link that leads nowhere is still something in the marker's place.
    std::os::unix::fs::symlink("nowhere", &marker).expect("linked");
    assert!(is_marked(&marker));

    let file = base.path().join("file");
    fs::write(&file, "").expect("written");
    assert!(is_marked(&file.join("hold")));
}
