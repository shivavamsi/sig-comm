#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::control::Request;
use sig_comm_core::health::Warnings;
use sig_comm_core::signal_service::ConnectFailure;
use sig_comm_daemon::shutdown::run_until_stopped;
use sig_comm_signal::simulation::SimulatedSignal;
use support::{Base, FakeHost, STUCK, ask, connect, report, set, surroundings};

const CHILD_STATE: &str = "SIG_COMM_STOPPING_STATE";
const CHILD_FOLDER: &str = "SIG_COMM_STOPPING_FOLDER";
const REACHED: &str = "reached";
const HOUR: Duration = Duration::from_hours(1);

/// A log writer that never returns from recording that the stop was forced.
struct StalledLog;

impl log::Log for StalledLog {
    fn enabled(&self, _metadata: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        while record.args().to_string() == "stop-forced" {
            thread::park();
        }
    }

    fn flush(&self) {}
}

/// A state that is never reached ends the child, so that the parent fails rather than waits.
fn until(condition: impl Fn() -> bool) {
    let started = Instant::now();
    while !condition() {
        if started.elapsed() > Duration::from_secs(10) {
            report("never reached");
            std::process::abort();
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// Brings the child daemon into `state`, then says so.
fn lead_into(state: String, base: PathBuf, host: Arc<FakeHost>, signal: SimulatedSignal) {
    thread::spawn(move || {
        match state.as_str() {
            "idle" => {}
            "connected" => until(|| signal.is_connected()),
            "stuck" | "stuck-log" => {
                until(|| signal.is_connected());
                set(&host.is_stuck, true);
                // Never answered, because the state thread is now stuck reading the settings.
                let layout = sig_comm_core::layout::Layout::new(&base);
                let _unanswered = ask(&layout, &Request::Reload {});
                return;
            }
            "linking" => {
                let layout = sig_comm_core::layout::Layout::new(&base);
                let mut administrator = connect(&layout).expect("connected");
                let request = Request::Link {};
                administrator.request(&request).expect("a code");
                report(REACHED);
                // The conversation stays open until the process ends.
                thread::sleep(HOUR);
                return;
            }
            _ => until(|| !signal.attempts().is_empty()),
        }
        report(REACHED);
    });
}

/// Runs as the daemon when the parent test asked for it.
fn serve_as_child() -> bool {
    let (Ok(state), Ok(folder)) = (std::env::var(CHILD_STATE), std::env::var(CHILD_FOLDER)) else {
        return false;
    };
    let base = Base::existing(PathBuf::from(folder));
    let host = Arc::new(FakeHost::default());
    let against = surroundings(Arc::clone(&host));
    let signal = against.signal.clone();
    match state.as_str() {
        "stuck-log" => {
            log::set_logger(&StalledLog).expect("no other logger");
            log::set_max_level(log::LevelFilter::Info);
        }
        "waiting" => signal.refuse(ConnectFailure::DelayRequested(HOUR)),
        "connecting" => signal.delay_connections(HOUR),
        _ => {}
    }
    let folder = base.path().to_owned();
    let announce = move || lead_into(state, folder, host, signal);
    run_until_stopped(
        base.layout(),
        move || against,
        Warnings::default(),
        announce,
    )
    .expect("served");
    true
}

fn start_child(state: &str, base: &Base) -> Child {
    Command::new(std::env::current_exe().expect("the test program"))
        .args([
            "stops_within_five_seconds_in_every_state",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_STATE, state)
        .env(CHILD_FOLDER, base.path())
        .stdout(Stdio::piped())
        .spawn()
        .expect("started")
}

/// How the child ended after `signal`, and how long that took.
fn stop(mut child: Child, state: &str, signal: &str) -> (ExitStatus, Duration) {
    let awaited = if state.starts_with("stuck") {
        STUCK
    } else {
        REACHED
    };
    let output = BufReader::new(child.stdout.take().expect("piped"));
    let mut lines = output.lines();
    let arrived = lines
        .by_ref()
        .any(|line| line.expect("readable") == awaited);
    assert!(arrived, "{state}: the child ended early");

    let asked_at = Instant::now();
    let sent = Command::new("kill")
        .args([&format!("-{signal}"), &child.id().to_string()])
        .status()
        .expect("kill runs");
    assert!(sent.success(), "{state}");
    loop {
        if let Some(status) = child.try_wait().expect("waited") {
            // Kept open until now, so that the child can write while it ends.
            drop(lines);
            return (status, asked_at.elapsed());
        }
        if asked_at.elapsed() > Duration::from_secs(10) {
            child.kill().expect("killed");
            panic!("{state}: still running after SIG{signal}");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stops_within_five_seconds_in_every_state() {
    if serve_as_child() {
        return;
    }
    for state in [
        "idle",
        "waiting",
        "connecting",
        "connected",
        "linking",
        "stuck",
        "stuck-log",
    ] {
        for signal in ["TERM", "INT"] {
            let base = Base::new();
            if state != "idle" {
                base.write_settings("");
                if state != "linking" {
                    base.link();
                }
            }
            let (status, took) = stop(start_child(state, &base), state, signal);
            assert!(took <= Duration::from_secs(5), "{state} {signal}: {took:?}");
            // Only a daemon that could not finish is ended by force.
            assert_eq!(
                status.success(),
                !state.starts_with("stuck"),
                "{state} {signal}: {status}"
            );
        }
    }
}
