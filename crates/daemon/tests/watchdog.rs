//! A daemon whose main or state thread stops moving ends, so that it is started again. One that
//! is only idle or offline is left alone.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::control::Request;
use sig_comm_core::health::Warnings;
use sig_comm_daemon::shutdown::run_until_stopped;
use sig_comm_daemon::watchdog;
use support::{Base, FakeHost, ask, set, surroundings};

const SCENARIO: &str = "SIG_COMM_WATCHDOG_SCENARIO";
const FOLDER: &str = "SIG_COMM_WATCHDOG_FOLDER";
/// The child ends with this when its watchdog acts.
const STALLED: i32 = 77;
/// Shorter than the real limit, which `core` tests, and longer than two of the daemon's beats.
const LIMIT: Duration = Duration::from_secs(12);
/// When a child brings its stall about, once the daemon has been seen to move.
const HEALTHY_FOR: Duration = Duration::from_secs(6);
const HOUR: Duration = Duration::from_hours(1);

/// Runs as the daemon, and stalls the thread the scenario names.
fn play(scenario: String, base: &Base) {
    let host = Arc::new(FakeHost::default());
    let against = surroundings(Arc::clone(&host));
    if scenario == "offline" {
        against.signal.set_reachable(false);
    }
    watchdog::watch(Duration::from_secs(1), LIMIT, || {
        #[expect(clippy::exit, reason = "what the daemon does when it is stalled")]
        std::process::exit(STALLED);
    })
    .expect("watching");
    let layout = base.layout();
    let announce = move || match scenario.as_str() {
        // The runtime has one thread, so a task that blocks it blocks the daemon's main thread.
        "main" => {
            tokio::spawn(async {
                tokio::time::sleep(HEALTHY_FOR).await;
                thread::sleep(HOUR);
            });
        }
        "state" => {
            thread::spawn(move || {
                thread::sleep(HEALTHY_FOR);
                set(&host.is_stuck, true);
                // Never answered: the state thread is stuck reading the settings.
                let _unanswered = ask(&layout, &Request::Reload {});
            });
        }
        _ => {}
    };
    run_until_stopped(
        base.layout(),
        move || against,
        Warnings::default(),
        announce,
    )
    .expect("served");
}

struct Daemon {
    scenario: &'static str,
    child: Child,
    /// Removed once the child is gone.
    _base: Base,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        // Both fail harmlessly once the child has ended and been waited for.
        let _already_ended = self.child.kill();
        let _already_waited = self.child.wait();
    }
}

fn start(scenario: &'static str) -> Daemon {
    let base = Base::new();
    base.write_settings("");
    base.link();
    let child = Command::new(std::env::current_exe().expect("the test program"))
        .args([
            "ends_a_daemon_with_a_stalled_thread_and_leaves_an_idle_one_running",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(SCENARIO, scenario)
        .env(FOLDER, base.path())
        .stdout(Stdio::null())
        .spawn()
        .expect("started");
    Daemon {
        scenario,
        child,
        _base: base,
    }
}

fn ended(daemon: &mut Daemon) -> Option<i32> {
    let status = daemon.child.try_wait().expect("waited")?;
    Some(status.code().unwrap_or_default())
}

#[test]
fn ends_a_daemon_with_a_stalled_thread_and_leaves_an_idle_one_running() {
    if let (Ok(scenario), Ok(folder)) = (std::env::var(SCENARIO), std::env::var(FOLDER)) {
        play(scenario, &Base::existing(folder.into()));
        return;
    }
    let started = Instant::now();
    let mut stalled = ["main", "state"].map(start);
    let mut healthy = ["idle", "offline"].map(start);

    for daemon in &mut stalled {
        let status = loop {
            if let Some(status) = ended(daemon) {
                break status;
            }
            assert!(
                started.elapsed() < HEALTHY_FOR + LIMIT + Duration::from_secs(12),
                "{}: still running",
                daemon.scenario
            );
            thread::sleep(Duration::from_millis(100));
        };
        assert_eq!(status, STALLED, "{}", daemon.scenario);
        assert!(started.elapsed() >= HEALTHY_FOR, "{}", daemon.scenario);
    }
    thread::sleep((HEALTHY_FOR + LIMIT + Duration::from_secs(6)).saturating_sub(started.elapsed()));
    for daemon in &mut healthy {
        assert_eq!(ended(daemon), None, "{}", daemon.scenario);
    }
}
