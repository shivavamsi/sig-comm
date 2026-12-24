//! What becomes of an accepted send: repeats, room, time, pace, turns and Signal asking for a
//! verification.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::Write as _;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::Outcome;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::send_state::FailureReason;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_store::Store;
use support::apps::{
    AGENT, App, Moving, Receiving, TERMINAL, TWO_APPS, leave_room_for, link_of, link_to, send_line,
    wait_until,
};
use support::{asks, decide};

/// Longer than the daemon needs to do what it is going to do at once.
const A_MOMENT: Duration = Duration::from_millis(600);
const A_MINUTE: Duration = Duration::from_mins(1);

/// The agent's connection once Alex has written, with the agent's scope.
fn agent(receiving: &mut Receiving) -> (App, String) {
    receiving.alex_writes("hello agent");
    let mut app = receiving.connect(AGENT);
    let scope = app.introduce("agent").scope_id;
    app.replayed();
    (app, scope)
}

/// The agent's connection anew, past what waits for it.
fn agent_again(receiving: &Receiving) -> App {
    receiving.introduced(AGENT, "agent", None)
}

fn send(app: &mut App, scope: &str, client_id: &str) -> Result<String, &'static str> {
    app.send(scope, client_id, "alex", client_id, "")
}

fn submissions_stay(receiving: &Receiving, count: usize) {
    wait_until("the submissions", || {
        receiving.signal.submissions() >= count
    });
    thread::sleep(A_MOMENT);
    assert_eq!(receiving.signal.submissions(), count);
}

#[test]
fn accepts_a_send_while_signal_is_out_of_reach_and_sends_it_later() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.set_reachable(false);

    assert!(send(&mut app, &scope, "later").is_ok());
    drop(app);
    receiving.restart();
    receiving.signal.set_reachable(true);

    let mut app = agent_again(&receiving);
    assert_eq!(app.result().outcome, Outcome::Sent);
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn gives_a_repeat_after_a_lost_answer_the_send_it_made() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    // The answer is never read.
    app.write(format!("{}\n", send_line(&scope, "once", "alex", "once", "")).as_bytes());
    wait_until("the message", || receiving.signal.submissions() == 1);
    drop(app);

    let mut app = agent_again(&receiving);
    let first = send(&mut app, &scope, "once").expect("the send it made");
    let second = send(&mut app, &scope, "once").expect("and again");

    assert_eq!(first, second);
    drop(app);
    assert_eq!(agent_again(&receiving).result().send_id, first);
    submissions_stay(&receiving, 1);
}

#[test]
fn refuses_a_client_id_for_something_else_while_what_was_asked_is_kept() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.set_reachable(false);
    let first = app
        .send(&scope, "c-1", "alex", "one", "")
        .expect("accepted");

    for (chat, text, more) in [
        ("alex", "two", ""),
        ("sam", "one", ""),
        ("alex", "one", r#","ttl_ms":1000"#),
    ] {
        let other = app.send(&scope, "c-1", chat, text, more);
        assert_eq!(other, Err("conflict"), "{chat} {text} {more}");
    }
    // Saying what was left unsaid is the same request.
    let said = app.send(
        &scope,
        "c-1",
        "alex",
        "one",
        r#","format":"plain","ttl_ms":86400000"#,
    );
    assert_eq!(said.as_ref(), Ok(&first));

    receiving.signal.set_reachable(true);
    assert_eq!(app.delivery().send_id, first);
    // Once only the ID is kept, it answers for anything.
    assert_eq!(app.send(&scope, "c-1", "alex", "two", ""), Ok(first));
    submissions_stay(&receiving, 1);
}

#[test]
fn makes_nothing_new_of_a_thousand_repeats_even_of_an_unknown_outcome() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.lose_next_submission_answer();
    let first = send(&mut app, &scope, "once").expect("accepted");
    assert_eq!(app.delivery().outcome, Outcome::Unknown);
    drop(app);

    for _ in 0..10 {
        receiving.restart();
        let mut app = agent_again(&receiving);
        for _ in 0..100 {
            assert_eq!(send(&mut app, &scope, "once").as_ref(), Ok(&first));
        }
    }

    submissions_stay(&receiving, 1);
}

#[test]
fn refuses_a_repeat_from_before_the_account_was_linked_anew() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    assert!(send(&mut app, &scope, "once").is_ok());
    assert_eq!(app.delivery().outcome, Outcome::Sent);
    drop(app);
    receiving.stop();
    link_to(&receiving.base, &receiving.signal);
    receiving.restart();

    let mut app = receiving.connect(AGENT);
    let welcome = app.introduce("agent");

    assert_ne!(welcome.scope_id, scope);
    assert_eq!(send(&mut app, &scope, "once"), Err("stale_scope"));
    submissions_stay(&receiving, 1);
}

fn unfinished(store: &Store, link: LinkNumber) -> usize {
    store.unfinished_parts(link).expect("read").len()
}

#[test]
fn refuses_a_send_when_the_queue_is_full_and_evicts_nothing() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (app, scope) = agent(&mut receiving);
    drop(app);
    receiving.stop();
    receiving.signal.set_reachable(false);
    leave_room_for(&receiving, 2);
    receiving.restart();
    let mut app = agent_again(&receiving);

    assert!(send(&mut app, &scope, "a").is_ok());
    assert!(send(&mut app, &scope, "b").is_ok());
    assert_eq!(send(&mut app, &scope, "c"), Err("capacity"));
    // What was accepted stays, and a repeat of it is answered.
    assert!(send(&mut app, &scope, "a").is_ok());

    drop(app);
    receiving.stop();
    let store = receiving.base.store();
    assert_eq!(unfinished(&store, link_of(&store)), 500);
}

#[test]
fn gives_up_a_send_whose_time_ran_out_before_it_could_go() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.set_reachable(false);
    let brief = app.send(&scope, "brief", "alex", "brief", r#","ttl_ms":60000"#);
    assert!(brief.is_ok());

    clock.move_on(A_MINUTE + Duration::from_secs(1));
    receiving.signal.set_reachable(true);

    let result = app.delivery();
    assert_eq!(result.outcome, Outcome::Failed);
    assert_eq!(result.reason.as_deref(), Some("expired"));
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn attempts_thirty_parts_in_any_minute_across_restarts() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    let (mut app, scope) = agent(&mut receiving);
    for number in 0..31 {
        assert!(send(&mut app, &scope, &format!("c-{number}")).is_ok());
    }
    submissions_stay(&receiving, 30);
    drop(app);
    receiving.restart();
    submissions_stay(&receiving, 30);

    clock.move_on(A_MINUTE + Duration::from_secs(1));
    let mut app = agent_again(&receiving);
    assert!(send(&mut app, &scope, "c-31").is_ok());

    submissions_stay(&receiving, 32);
}

#[test]
fn takes_turns_between_apps_however_much_one_has_queued() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.sam_writes("hello terminal");
    let (mut agent, scope) = agent(&mut receiving);
    let mut terminal = receiving.connect(TERMINAL);
    let other_scope = terminal.introduce("terminal").scope_id;
    receiving.signal.set_reachable(false);
    for client_id in ["a-1", "a-2", "a-3"] {
        assert!(send(&mut agent, &scope, client_id).is_ok());
    }
    assert!(terminal.send(&other_scope, "t-1", "sam", "t-1", "").is_ok());
    drop((agent, terminal));
    receiving.stop();
    // Room for two more attempts in this minute.
    let mut store = receiving.base.store();
    let link = link_of(&store);
    for _ in 0..28 {
        let noted = store.attempt(link, |change| change.note_attempt(SystemTime::now()));
        assert!(matches!(noted, Ok(Ok(()))));
    }
    drop(store);
    receiving.signal.set_reachable(true);
    receiving.restart();

    submissions_stay(&receiving, 2);
    assert_eq!(receiving.alex.reads().len(), 1);
    assert_eq!(receiving.sam.reads().len(), 1);
}

/// Sends twice while Signal asks for a verification, which holds both.
fn challenged(receiving: &mut Receiving) -> (App, String) {
    let (mut app, scope) = agent(receiving);
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::Challenged(None));
    assert!(send(&mut app, &scope, "first").is_ok());
    assert!(send(&mut app, &scope, "second").is_ok());
    submissions_stay(receiving, 1);
    (app, scope)
}

fn allow_one_attempt(receiving: &Receiving, accepted: bool) -> Answer {
    let (client, question) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert!(matches!(question, Answer::Confirm { .. }), "{question:?}");
    decide(client, &question, accepted)
}

#[test]
fn holds_every_send_until_an_administrator_allows_one_attempt() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (app, _scope) = challenged(&mut receiving);
    drop(app);
    // A restart allows nothing, and nor does declining.
    receiving.restart();
    assert!(matches!(
        allow_one_attempt(&receiving, false),
        Answer::Refused { .. }
    ));
    submissions_stay(&receiving, 1);

    assert_eq!(allow_one_attempt(&receiving, true), Answer::done());

    // Signal takes it, so the hold is over and the other one follows.
    submissions_stay(&receiving, 3);
    assert_eq!(receiving.alex.reads().len(), 2);
}

#[test]
fn holds_again_when_the_allowed_attempt_is_not_accepted() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (_app, _scope) = challenged(&mut receiving);
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::Challenged(None));

    assert_eq!(allow_one_attempt(&receiving, true), Answer::done());

    submissions_stay(&receiving, 2);
    assert_eq!(receiving.alex.reads().len(), 0);
}

#[test]
fn keeps_the_wait_that_came_with_a_verification_request_for_every_chat() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    receiving.sam_writes("hello terminal");
    let (mut app, scope) = agent(&mut receiving);
    let mut terminal = receiving.connect(TERMINAL);
    let other_scope = terminal.introduce("terminal").scope_id;
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::Challenged(Some(A_MINUTE)));
    assert!(send(&mut app, &scope, "first").is_ok());
    submissions_stay(&receiving, 1);
    assert!(terminal.send(&other_scope, "t-1", "sam", "t-1", "").is_ok());

    assert_eq!(allow_one_attempt(&receiving, true), Answer::done());

    // The administrator allows an attempt, not one before the time Signal named.
    submissions_stay(&receiving, 1);
    clock.move_on(A_MINUTE + Duration::from_secs(1));
    assert!(send(&mut app, &scope, "later").is_ok());
    wait_until("the allowed attempt", || receiving.signal.submissions() > 1);
}

#[test]
fn never_repeats_an_allowed_attempt_whose_outcome_is_unknown() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, _scope) = challenged(&mut receiving);
    receiving.signal.lose_next_submission_answer();

    assert_eq!(allow_one_attempt(&receiving, true), Answer::done());

    assert_eq!(app.delivery().outcome, Outcome::Unknown);
    // The hold stands, so the other one waits.
    submissions_stay(&receiving, 2);
}

#[test]
fn gives_the_result_of_a_send_that_ended_as_the_daemon_stopped() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    receiving.signal.set_reachable(false);
    let send_id = send(&mut app, &scope, "once").expect("accepted");
    drop(app);
    receiving.stop();
    // The send ends, and the daemon stops before the app is given its result.
    let mut store = receiving.base.store();
    let link = link_of(&store);
    store
        .end_sends(link, |_| Some(FailureReason::Expired))
        .expect("ended");
    drop(store);
    receiving.restart();

    let result = agent_again(&receiving).result();

    assert_eq!(result.send_id, send_id);
    assert_eq!(result.reason.as_deref(), Some("expired"));
}

/// Run by hand on a release build: the target is 15 ms from the request to the send ID.
#[test]
#[ignore = "a measurement, run by hand"]
fn measures_the_time_to_accept_a_send() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = agent(&mut receiving);
    // Nothing goes out meanwhile, so that only accepting is timed.
    receiving.signal.set_reachable(false);
    let mut taken: Vec<Duration> = (0..400)
        .map(|number| {
            let client_id = format!("c-{number}");
            let started = Instant::now();
            assert!(send(&mut app, &scope, &client_id).is_ok());
            started.elapsed()
        })
        .collect();
    // Whether accepting slows down as the queue fills.
    let median_of = |mut taken: Vec<Duration>| {
        taken.sort_unstable();
        taken[taken.len() / 2]
    };
    let (first, last) = (taken[..100].to_vec(), taken[300..].to_vec());
    let mut out = std::io::stdout();
    writeln!(
        out,
        "median of the first 100 {:?}, of the last 100 {:?}",
        median_of(first),
        median_of(last)
    )
    .expect("written");
    taken.sort_unstable();
    let at = |percent: usize| taken[taken.len() * percent / 100 - 1];
    writeln!(
        out,
        "request to send ID: median {:?}, p99 {:?}, longest {:?}",
        at(50),
        at(99),
        at(100)
    )
    .expect("written");
}
