//! NF-3: the time from the last byte of a send request to the encrypted message being handed to
//! the connection, durable acceptance included. Signal is simulated, so the network and the
//! recipient are no part of it. Also: outages neither lose an accepted send nor repeat one.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::notification::{Notification, Outcome};
use sig_comm_contract::response::ServerLine;
use support::apps::{
    AGENT, App, Moving, Receiving, TWO_APPS, introduced, send_line, status_of, wait_until,
};
use support::report;

/// Sends that set the session up, which the budget does not cover.
const WARM_SENDS: usize = 3;
const BUDGET: Duration = Duration::from_millis(50);
const TEXT_BYTES: usize = 1_024;

/// The value that `percent` of the samples do not exceed, by the nearest-rank method.
fn percentile(samples: &[Duration], percent: usize) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = (percent * sorted.len()).div_ceil(100);
    sorted[rank.saturating_sub(1)]
}

fn is_within_budget(p99: Duration) -> bool {
    p99 < BUDGET
}

/// The agent's connection once it has taken over the message Alex wrote, which is what makes the
/// chat's timer known.
fn ready_to_send(receiving: &mut Receiving) -> (App, String) {
    let layout = receiving.base.layout();
    let (mut agent, hello) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    receiving.alex_writes("hi");
    let message = agent.message();
    agent.ack(&message.event_id).expect("taken over");
    (agent, hello.scope_id)
}

/// Nothing is queued, so the next send waits behind nothing.
fn has_no_backlog(receiving: &Receiving) -> bool {
    status_of(&receiving.base, &receiving.host, 0)
        .and_then(|status| status.facts.totals?.queue)
        .is_some_and(|queue| queue.unfinished_parts == 0 && queue.waiting_events == 0)
}

/// How long one send of a 1 KiB text takes, from its last byte to its submission.
fn timed_send(receiving: &Receiving, agent: &mut App, scope: &str, number: usize) -> Duration {
    let text = format!("{number:0>TEXT_BYTES$}");
    let line = send_line(scope, &format!("c-{number}"), "alex", &text, "");
    let submitted_before = receiving.signal.submissions();
    assert!(agent.write(line.as_bytes()));
    let started = Instant::now();
    assert!(agent.write(b"\n"));

    let (mut is_accepted, mut result) = (false, None);
    while !(is_accepted && result.is_some()) {
        match agent.next() {
            Some(ServerLine::Result { .. }) => is_accepted = true,
            Some(ServerLine::Notification(Notification::Delivery(delivery))) => {
                assert_eq!(delivery.outcome, Outcome::Sent, "send {number}");
                result = Some(delivery.event_id);
            }
            // The chat stopped being blocked when its timer was learned, and the app is told.
            Some(ServerLine::Notification(Notification::Health { .. })) => {}
            other => panic!("send {number}: {other:?}"),
        }
    }
    agent.ack(&result.expect("a result")).expect("acknowledged");
    let submitted = receiving.signal.submission_times()[submitted_before];
    submitted.saturating_duration_since(started)
}

/// One run: a warm session, then `sends` sends `apart`, each with nothing queued before it.
fn measure(sends: usize, apart: Duration) -> Vec<Duration> {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    for number in 0..WARM_SENDS {
        timed_send(&receiving, &mut agent, &scope, number);
    }
    // The limit counts 30 attempts in any minute, so the warm ones have to leave it first.
    thread::sleep(apart * 30);
    let taken = (WARM_SENDS..WARM_SENDS + sends)
        .map(|number| {
            thread::sleep(apart);
            assert!(has_no_backlog(&receiving), "before send {number}");
            timed_send(&receiving, &mut agent, &scope, number)
        })
        .collect();
    let arrived = receiving.alex.reads();
    assert_eq!(arrived.len(), WARM_SENDS + sends);
    taken
}

#[test]
fn takes_the_nearest_rank_for_a_percentile() {
    let millis = |count: u64| (1..=count).map(Duration::from_millis).collect::<Vec<_>>();
    assert_eq!(percentile(&millis(100), 99), Duration::from_millis(99));
    assert_eq!(percentile(&millis(1_000), 99), Duration::from_millis(990));
    assert_eq!(percentile(&millis(10), 99), Duration::from_millis(10));
    assert_eq!(percentile(&millis(1), 50), Duration::from_millis(1));
    let mut reversed = millis(100);
    reversed.reverse();
    assert_eq!(percentile(&reversed, 50), Duration::from_millis(50));
}

#[test]
fn takes_only_what_is_below_the_budget() {
    assert!(is_within_budget(Duration::from_micros(49_999)));
    assert!(!is_within_budget(Duration::from_millis(50)));
}

#[test]
fn times_a_send_up_to_its_submission() {
    for taken in measure(2, Duration::ZERO) {
        assert!(
            taken > Duration::ZERO && taken < Duration::from_secs(5),
            "{taken:?}"
        );
    }
}

/// About 36 minutes, at the pace the send limit allows, on a computer that is kept awake.
/// Run it on a release build:
/// `cargo test --release -p sig-comm-daemon --all-features --test latency -- --ignored --nocapture`
#[test]
#[ignore = "takes 36 minutes"]
fn meets_the_latency_budget_over_a_thousand_sends() {
    let (on_the_clock, awake) = (SystemTime::now(), Instant::now());
    let taken = measure(1_000, Duration::from_secs(2));
    // The time awake stands still while the computer sleeps, and the time of day does not.
    let slept = on_the_clock
        .elapsed()
        .expect("the clock went on")
        .saturating_sub(awake.elapsed());
    assert!(
        slept < Duration::from_secs(1),
        "the computer slept for {slept:?}: discard this run and measure again"
    );
    let p99 = percentile(&taken, 99);
    let slow: Vec<_> = taken
        .iter()
        .enumerate()
        .filter(|(_, taken)| **taken > Duration::from_secs(1))
        .collect();
    report(&format!(
        "controlled connection, {} sends of {TEXT_BYTES} bytes: median {:?}, p99 {p99:?}, \
         longest {:?}, over a second (by position) {slow:?}",
        taken.len(),
        percentile(&taken, 50),
        percentile(&taken, 100),
    ));
    assert!(is_within_budget(p99), "p99 {p99:?}");
}

/// Reads results until each of `sends` has one, and says how each ended. None is acknowledged
/// on the way, because waiting for that answer would read past the results that follow.
fn outcomes(agent: &mut App, sends: &[String]) -> BTreeMap<String, Outcome> {
    let mut ended = BTreeMap::new();
    while ended.len() < sends.len() {
        let delivery = agent.result();
        let earlier = ended.insert(delivery.send_id.clone(), delivery.outcome);
        assert_eq!(earlier, None, "a send with two results");
    }
    ended
}

/// A deliberate outcome is told. Silent loss and a second copy are neither.
#[test]
fn neither_loses_nor_repeats_a_send_across_outages_and_sleep() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock) as _);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    let mut sends = Vec::new();
    let mut send = |agent: &mut App, scope: &str, text: &str| {
        let send_id = agent.send(scope, text, "alex", text, "").expect("accepted");
        sends.push(send_id);
    };

    send(&mut agent, &scope, "one");
    wait_until("one", || receiving.signal.submissions() == 1);
    receiving.signal.drop_connection();
    send(&mut agent, &scope, "two");
    wait_until("two", || receiving.signal.submissions() == 2);
    receiving.signal.lose_next_submission_answer();
    send(&mut agent, &scope, "three");
    wait_until("three", || receiving.signal.submissions() == 3);
    receiving.signal.set_reachable(false);
    receiving.signal.drop_connection();
    send(&mut agent, &scope, "four");
    clock.sleep_through(Duration::from_hours(2));
    receiving.signal.set_reachable(true);
    wait_until("four", || receiving.signal.submissions() == 4);
    send(&mut agent, &scope, "five");
    wait_until("five", || receiving.signal.submissions() == 5);

    // Results that came while a later send was asked are replayed to a new connection.
    drop(agent);
    let layout = receiving.base.layout();
    let (mut agent, _) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    let ended = outcomes(&mut agent, &sends);
    let mut arrived = BTreeMap::new();
    for received in receiving.alex.reads() {
        *arrived.entry(received.text).or_insert(0) += 1;
    }
    for (send_id, text) in sends.iter().zip(["one", "two", "three", "four", "five"]) {
        let copies = arrived.get(text).copied().unwrap_or(0);
        match ended[send_id] {
            Outcome::Sent => assert_eq!(copies, 1, "{text}"),
            // It may have arrived, and was not tried again.
            Outcome::Unknown => assert!(copies <= 1, "{text}: {copies}"),
            Outcome::Failed => assert_eq!(copies, 0, "{text}"),
        }
    }
}

fn set_mode(folder: &Path, mode: u32) {
    fs::set_permissions(folder, Permissions::from_mode(mode)).expect("set");
}

/// A disk that cannot be read blocks the daemon. What it had accepted is kept and goes once.
#[test]
fn sends_what_it_had_accepted_once_after_a_disk_failure() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving.signal.set_reachable(false);
    receiving.signal.drop_connection();
    let send_id = agent
        .send(&scope, "c-1", "alex", "kept", "")
        .expect("accepted");
    drop(agent);
    receiving.stop();
    let data = receiving.base.layout().data_folder();
    set_mode(&data, 0o000);
    receiving.restart();
    receiving.signal.set_reachable(true);
    let is_ready = status_of(&receiving.base, &receiving.host, 0).map(|status| status.ready);
    set_mode(&data, 0o700);
    assert_eq!(is_ready, Some(false), "a disk it cannot read");
    assert_eq!(receiving.signal.submissions(), 0);

    receiving.restart();
    wait_until("the send", || receiving.signal.submissions() == 1);

    let layout = receiving.base.layout();
    let (mut agent, _) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    let ended = outcomes(&mut agent, std::slice::from_ref(&send_id));
    assert_eq!(ended[&send_id], Outcome::Sent);
    assert_eq!(receiving.alex.reads().len(), 1);
}
