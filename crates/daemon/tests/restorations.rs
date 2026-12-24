#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::time::Duration;

use sig_comm_contract::status::StatusReport;
use sig_comm_core::signal_service::ConnectFailure;
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_daemon::state::{Reloaded, StateCommand};
use support::connection::{Computer, within};
use tokio::sync::oneshot;
use tokio::time::sleep;

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// Long enough for a connection to count as a working one.
const STABLE: Duration = seconds(61);
const HOUR: Duration = Duration::from_hours(1);

fn warns_about_the_clock(status: &StatusReport) -> bool {
    status
        .warnings
        .iter()
        .any(|warning| warning.contains("clock"))
}

#[tokio::test(start_paused = true)]
async fn connects_at_launch_and_closes_when_stopped() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    assert!(computer.connects().await <= seconds(30));
    daemon.stop().await;
    assert_eq!(computer.signal.open_connections(), 0);
    let attempts = computer.signal.attempts().len();
    sleep(HOUR).await;
    assert_eq!(computer.signal.attempts().len(), attempts);
}

// Real time: with a paused clock, a task that never waits would keep the limit from passing.
#[tokio::test]
async fn ends_once_nobody_is_left_to_stop_it() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    daemon.abandon().await;
    assert_eq!(computer.signal.open_connections(), 0);
}

#[tokio::test(start_paused = true)]
async fn restores_the_connection_two_hundred_times_within_thirty_seconds() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    for restoration in 0..200 {
        sleep(STABLE).await;
        let took = match restoration % 4 {
            0 => {
                computer
                    .reconnects_after(|| computer.signal.drop_connection())
                    .await
            }
            1 => {
                computer.set_network(false);
                sleep(seconds(40)).await;
                computer
                    .reconnects_after(|| computer.set_network(true))
                    .await
            }
            other => {
                let length = if other == 2 { seconds(1) } else { HOUR };
                computer
                    .reconnects_after(|| {
                        computer.signal.silence_connection();
                        computer.clock.computer_sleeps(length);
                    })
                    .await
            }
        };
        assert!(took <= seconds(30), "restoration {restoration}: {took:?}");
    }
    assert_eq!(computer.signal.most_connections_at_once(), 1);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn checks_the_connection_within_five_seconds_of_waking_or_the_network_returning() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    for expected in 1..=3 {
        sleep(STABLE).await;
        if expected == 3 {
            set_interface(&computer, false);
            sleep(seconds(6)).await;
            set_interface(&computer, true);
        } else {
            computer.clock.computer_sleeps(seconds(expected));
        }
        let checks = usize::try_from(expected).expect("small");
        within(seconds(5), || computer.signal.checks() == checks).await;
    }
    // The connection worked each time, so it was kept.
    assert_eq!(computer.signal.attempts().len(), 1);
    daemon.stop().await;
}

/// The interface goes, while the open connection itself keeps working.
fn set_interface(computer: &Computer, is_there: bool) {
    support::set(&computer.host.has_network, is_there);
}

#[tokio::test(start_paused = true)]
async fn waits_longer_while_connections_fail_right_after_succeeding() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    for _ in 0..7 {
        within(seconds(61), || computer.signal.is_connected()).await;
        computer.signal.drop_connection();
    }
    let attempts = computer.signal.attempts();
    let gap = |index: usize| attempts[index] - attempts[index - 1];
    assert!(gap(1) <= seconds(3), "{:?}", gap(1));
    assert!(
        gap(6) >= seconds(30) && gap(6) <= seconds(61),
        "{:?}",
        gap(6)
    );
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn starts_the_waits_over_when_the_network_returns() {
    let computer = Computer::new();
    computer.signal.set_reachable(false);
    let daemon = computer.start_daemon();
    sleep(HOUR).await;
    // Just after an attempt, the next one by the clock is at least half a minute away.
    let attempts = computer.signal.attempts().len();
    within(seconds(61), || computer.signal.attempts().len() > attempts).await;
    set_interface(&computer, false);
    sleep(seconds(6)).await;

    // The interface returns, and Signal itself only one attempt later.
    let before = computer.signal.attempts().len();
    set_interface(&computer, true);
    within(seconds(6), || computer.signal.attempts().len() > before).await;
    computer.signal.set_reachable(true);
    let took = computer.connects().await;
    assert!(took <= seconds(3), "{took:?}");
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn gives_up_a_hanging_attempt_when_the_network_returns() {
    let computer = Computer::new();
    computer.signal.delay_connections(HOUR);
    let daemon = computer.start_daemon();
    within(seconds(1), || computer.signal.attempts().len() == 1).await;
    set_interface(&computer, false);
    sleep(seconds(6)).await;

    computer.signal.delay_connections(Duration::ZERO);
    set_interface(&computer, true);
    let took = computer.connects().await;
    assert!(took <= seconds(6), "{took:?}");
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn keeps_trying_offline_without_hurrying_and_stays_usable() {
    let computer = Computer::new();
    computer.signal.set_reachable(false);
    let daemon = computer.start_daemon();
    sleep(HOUR).await;
    let attempts = computer.signal.attempts().len();
    assert!((55..=130).contains(&attempts), "{attempts}");
    assert_eq!(
        daemon.state.report().blocked,
        [],
        "being offline blocks nothing"
    );
    let (reply, answered) = oneshot::channel();
    daemon.state.handle(StateCommand::Reload(Vec::new(), reply));
    assert_eq!(answered.await, Ok(Ok(Reloaded::Done(Withdrawn::default()))));
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn stays_away_as_long_as_signal_asks_even_across_a_restart() {
    let computer = Computer::new();
    computer.signal.refuse(ConnectFailure::DelayRequested(HOUR));
    let daemon = computer.start_daemon();
    within(seconds(1), || computer.signal.attempts().len() == 1).await;
    for _ in 0..10 {
        set_interface(&computer, false);
        sleep(seconds(30)).await;
        set_interface(&computer, true);
        computer.clock.computer_sleeps(seconds(1));
        sleep(seconds(30)).await;
    }
    daemon.stop().await;
    assert_eq!(computer.signal.attempts().len(), 1);

    let restarted = computer.start_daemon();
    sleep(Duration::from_mins(49)).await;
    assert_eq!(computer.signal.attempts().len(), 1);
    within(Duration::from_mins(2), || computer.signal.is_connected()).await;
    restarted.stop().await;
}

#[tokio::test(start_paused = true)]
async fn does_not_hurry_when_asked_to_wait_no_time() {
    let computer = Computer::new();
    for _ in 0..1_000 {
        let none = ConnectFailure::DelayRequested(Duration::ZERO);
        computer.signal.refuse(none);
    }
    let daemon = computer.start_daemon();
    sleep(seconds(10)).await;
    let attempts = computer.signal.attempts().len();
    assert!(attempts <= 5, "{attempts}");
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn counts_sleep_towards_the_delay_signal_asked_for() {
    let computer = Computer::new();
    computer.signal.refuse(ConnectFailure::DelayRequested(HOUR));
    let daemon = computer.start_daemon();
    within(seconds(1), || computer.signal.attempts().len() == 1).await;
    computer.clock.computer_sleeps(HOUR);
    computer.connects().await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn doubts_the_clock_after_a_long_sleep_until_signal_confirms_it() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    assert!(!warns_about_the_clock(&daemon.state.report()));

    computer.signal.delay_connections(seconds(20));
    computer.clock.computer_sleeps(seconds(11));
    within(seconds(6), || warns_about_the_clock(&daemon.state.report())).await;
    within(seconds(30), || {
        !warns_about_the_clock(&daemon.state.report())
    })
    .await;
    assert_eq!(computer.signal.attempts().len(), 2);
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn doubts_a_clock_set_back_for_as_long_as_it_disagrees_with_signal() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;

    computer.clock.set(Duration::ZERO, HOUR);
    within(seconds(6), || warns_about_the_clock(&daemon.state.report())).await;
    sleep(STABLE).await;
    assert!(warns_about_the_clock(&daemon.state.report()));

    computer.clock.set(Duration::ZERO, Duration::ZERO);
    within(seconds(30), || {
        !warns_about_the_clock(&daemon.state.report())
    })
    .await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn accepts_a_minute_of_difference_from_signal_and_no_more() {
    for (ahead, behind, is_doubted) in [
        (seconds(60), Duration::ZERO, false),
        (Duration::ZERO, seconds(60), false),
        (seconds(61), Duration::ZERO, true),
        (Duration::ZERO, seconds(61), true),
    ] {
        let computer = Computer::new();
        computer.clock.set(ahead, behind);
        let daemon = computer.start_daemon();
        computer.connects().await;
        sleep(seconds(1)).await;
        let report = daemon.state.report();
        assert_eq!(
            warns_about_the_clock(&report),
            is_doubted,
            "{ahead:?} {behind:?}"
        );
        daemon.stop().await;
    }
}

#[tokio::test(start_paused = true)]
async fn doubts_a_clock_behind_the_last_time_it_was_trusted() {
    let computer = Computer::new();
    let daemon = computer.start_daemon();
    computer.connects().await;
    sleep(seconds(1)).await;
    daemon.stop().await;

    computer.clock.set(Duration::ZERO, HOUR);
    computer.signal.set_reachable(false);
    let restarted = computer.start_daemon();
    assert!(warns_about_the_clock(&restarted.state.report()));
    restarted.stop().await;
}

#[tokio::test(start_paused = true)]
async fn stops_trying_once_signal_refuses_the_version() {
    let computer = Computer::new();
    computer.signal.refuse(ConnectFailure::VersionExpired);
    let daemon = computer.start_daemon();
    sleep(HOUR).await;
    assert_eq!(computer.signal.attempts().len(), 1);
    let report = daemon.state.report();
    assert!(
        report
            .blocked
            .iter()
            .any(|problem| problem.reason.contains("no longer accepts")),
        "{report:?}"
    );
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn does_not_connect_while_blocked() {
    let computer = Computer::new();
    std::fs::remove_file(computer.base.layout().settings_file()).expect("removed");
    let daemon = computer.start_daemon();
    sleep(HOUR).await;
    assert_eq!(computer.signal.attempts().len(), 0);

    computer.base.write_settings("");
    let (reply, _answer) = oneshot::channel();
    daemon.state.handle(StateCommand::Reload(Vec::new(), reply));
    computer.connects().await;
    daemon.stop().await;
}

#[tokio::test(start_paused = true)]
async fn stops_at_once_while_waiting_or_connecting() {
    for connecting in [false, true] {
        let computer = Computer::new();
        if connecting {
            computer.signal.delay_connections(HOUR);
        } else {
            computer.signal.refuse(ConnectFailure::DelayRequested(HOUR));
        }
        let daemon = computer.start_daemon();
        sleep(seconds(2)).await;
        daemon.stop().await;
    }
}
