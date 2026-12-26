//! A change of trust or of assignments takes back what has not been handed over, and says what.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::{BufRead, BufReader, Write, stdout};
use std::process::Stdio;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::notification::{Notification, Outcome};
use sig_comm_contract::reload::Withdrawal;
use sig_comm_contract::status::StatusReport;
use sig_comm_core::admission::DiscardReason;
use sig_comm_core::client_request::{ClientId, TextFormat};
use sig_comm_core::clock::Clock;
use sig_comm_core::formatting::Part;
use sig_comm_core::health::Warnings;
use sig_comm_core::name::Name;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::send_request::Asked;
use sig_comm_core::send_state::SendId;
use sig_comm_core::submission_answer::SubmissionAnswer;
use sig_comm_core::text_message::{EventId, TextMessage};
use sig_comm_daemon::state::{DaemonState, StateCommand, TrustCommand};
use sig_comm_daemon::state_thread::Worker;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_store::{AppSend, NewSend};
use support::apps::{
    AGENT, ALEX, App, Moving, Receiving, SAM, TERMINAL, TWO_APPS, an_identity, approve,
    fill_waiting, installed, introduced, leave_room_for, link_of, wait_until,
};
use support::{Base, FIRST_ACCOUNT, FakeHost, asks, decide, report, run_again};
use tokio::sync::oneshot;

/// The agent has both chats.
const AGENT_HAS_BOTH: &str = r#"
[apps.agent]
user_id = 502
chats = ["alex", "sam"]

[apps.terminal]
user_id = 503
chats = []
"#;

/// Alex's chat has moved from the agent to the terminal.
const ALEX_MOVED: &str = r#"
[apps.agent]
user_id = 502
chats = ["sam"]

[apps.terminal]
user_id = 503
chats = ["alex"]
"#;

fn untrust() -> Request {
    Request::Untrust {
        alias: "alex".to_owned(),
    }
}

/// What the administrator is told the change took back.
fn told(receiving: &Receiving, request: &Request) -> Withdrawal {
    let (_client, answer) = asks(&receiving.base, &receiving.host, request);
    let Answer::Ok { result } = answer else {
        panic!("refused: {answer:?}");
    };
    Withdrawal::from_value(result).expect("what was withdrawn")
}

const fn took_back(discarded_messages: u64, stopped_sends: u64) -> Withdrawal {
    Withdrawal {
        discarded_messages,
        stopped_sends,
        uncertain_sends: Vec::new(),
    }
}

/// A connection of an app, which may have had one a moment ago, with its scope.
fn connected(receiving: &Receiving, user_id: u32, app: &str) -> (App, String) {
    let layout = receiving.base.layout();
    let (connection, hello) = introduced(&layout, &receiving.host, user_id, app, None);
    (connection, hello.scope_id)
}

/// The agent's connection once it has taken over the one message Alex wrote, which is what makes
/// the chat's timer known.
fn ready_to_send(receiving: &mut Receiving) -> (App, String) {
    let (mut agent, scope) = connected(receiving, AGENT, "agent");
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    receiving.alex_writes("hi");
    let message = agent.message();
    agent.ack(&message.event_id).expect("taken over");
    (agent, scope)
}

/// The send, how it ended and why.
type Ended = (String, Outcome, Option<String>);

/// The texts the replay holds, and the results.
fn replayed(app: &mut App) -> (Vec<String>, Vec<Ended>) {
    let mut texts = Vec::new();
    let mut results = Vec::new();
    loop {
        match app.notification() {
            Notification::Message(message) => texts.push(message.text),
            Notification::Delivery(delivery) => {
                results.push((delivery.send_id, delivery.outcome, delivery.reason));
            }
            Notification::ReplayEnd {} => return (texts, results),
            other @ Notification::Health { .. } => panic!("unexpected: {other:?}"),
        }
    }
}

fn stopped(send_id: &str) -> Vec<Ended> {
    let reason = Some("access_removed".to_owned());
    vec![(send_id.to_owned(), Outcome::Failed, reason)]
}

fn move_alex(receiving: &Receiving) -> Withdrawal {
    receiving.base.write_settings(ALEX_MOVED);
    told(receiving, &Request::Reload {})
}

#[test]
fn discards_and_stops_what_waits_for_a_removed_contact() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("one");
    receiving.leave_for_agent("two");
    let (mut app, scope) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut app).0, ["one", "two"]);
    receiving.signal.set_reachable(false);
    let send = app
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");

    let told = told(&receiving, &untrust());

    assert_eq!(told, took_back(2, 1));
    drop(app);
    let (mut app, _) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut app), (Vec::new(), stopped(&send)));
    receiving.signal.set_reachable(true);
    receiving.restart();
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn says_nothing_was_withdrawn_when_nothing_waited() {
    let receiving = Receiving::start(TWO_APPS);

    let (_client, answer) = asks(&receiving.base, &receiving.host, &untrust());

    assert_eq!(answer, Answer::done());
}

#[test]
fn records_unknown_when_no_answer_is_in_within_a_second() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = ready_to_send(&mut receiving);
    receiving
        .signal
        .delay_submission_answers(Duration::from_secs(5));
    let send = app
        .send(&scope, "c-1", "alex", "on its way", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() == 1);
    let asked = Instant::now();

    let told = told(&receiving, &untrust());

    let taken = asked.elapsed();
    assert!(
        taken >= Duration::from_secs(1) && taken < Duration::from_secs(2),
        "{taken:?}"
    );
    assert_eq!(
        (told.stopped_sends, told.uncertain_sends),
        (1, vec![send.clone()])
    );
    // The connection ended with the chat it lost.
    let result = connected(&receiving, AGENT, "agent").0.result();
    assert_eq!((result.send_id, result.outcome), (send, Outcome::Unknown));
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn reports_sent_what_signal_answers_within_the_second() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut app, scope) = ready_to_send(&mut receiving);
    receiving
        .signal
        .delay_submission_answers(Duration::from_millis(300));
    app.send(&scope, "c-1", "alex", "on its way", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() == 1);

    let (_client, answer) = asks(&receiving.base, &receiving.host, &untrust());

    assert_eq!(answer, Answer::done());
    assert!(app.is_closed());
    let result = connected(&receiving, AGENT, "agent").0.result();
    assert_eq!(result.outcome, Outcome::Sent);
}

/// Longer than a change waits for an answer, and short of the time an answer is waited for at all.
const LATE: Duration = Duration::from_millis(1_700);

/// Starts an attempt to Alex, takes Alex's trust away before Signal has answered it, and returns
/// the terminal's connection, which may send to Sam, with its scope.
fn given_up_on(receiving: &mut Receiving, agent: &mut App, scope: &str) -> (App, String) {
    receiving.sam_writes("hi");
    let terminal = connected(receiving, TERMINAL, "terminal");
    let before = receiving.signal.submissions();
    agent
        .send(scope, "c-late", "alex", "on its way", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() > before);
    let told = told(receiving, &untrust());
    assert_eq!(told.uncertain_sends.len(), 1);
    terminal
}

#[test]
fn waits_as_signal_asked_though_the_answer_came_after_a_change_gave_up_on_it() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving.signal.delay_submission_answers(LATE);
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_mins(1)));
    let (mut terminal, other_scope) = given_up_on(&mut receiving, &mut agent, &scope);

    terminal
        .send(&other_scope, "t-1", "sam", "after", "")
        .expect("accepted");

    // Past the late answer, and time enough for a send that nothing holds.
    thread::sleep(Duration::from_secs(2));
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn sends_again_once_a_late_answer_shows_that_signal_took_the_allowed_attempt() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::Challenged(None));
    agent
        .send(&scope, "c-1", "alex", "held", "")
        .expect("accepted");
    // Signal has the submission before the daemon has recorded its answer.
    wait_until("the challenge", || {
        let warnings = agent.health().health.warnings;
        warnings.iter().any(|name| name == "challenge_required")
    });
    receiving.signal.delay_submission_answers(LATE);
    let (client, question) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert_eq!(decide(client, &question, true), Answer::done());
    // The allowed attempt is the one held, and it is what the change gives up on.
    wait_until("the allowed attempt", || {
        receiving.signal.submissions() == 2
    });
    receiving.sam_writes("hi");
    let (mut terminal, other_scope) = connected(&receiving, TERMINAL, "terminal");
    assert_eq!(told(&receiving, &untrust()).uncertain_sends.len(), 1);

    terminal
        .send(&other_scope, "t-1", "sam", "after", "")
        .expect("accepted");

    wait_until("the next send", || receiving.signal.submissions() == 3);
}

#[test]
fn reports_an_unknown_outcome_although_the_app_takes_results_over_at_once() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    // Signal answers within the time the change waits, and does not say what became of it.
    receiving
        .signal
        .delay_submission_answers(Duration::from_millis(300));
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::InDoubt);
    agent
        .send(&scope, "c-1", "alex", "on its way", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() == 1);

    let told = thread::scope(|threads| {
        let change = threads.spawn(|| told(&receiving, &untrust()));
        // The change ends the connection, and the app is back at once.
        assert!(agent.is_closed());
        let (mut agent, _scope) = connected(&receiving, AGENT, "agent");
        let result = agent.result();
        agent.ack(&result.event_id).expect("taken over");
        change.join().expect("told")
    });

    assert_eq!(told.stopped_sends, 1);
    assert_eq!(told.uncertain_sends.len(), 1);
}

/// Only the terminal is left, which is what removing the agent leaves.
const WITHOUT_AGENT: &str = r#"
[apps.terminal]
user_id = 503
chats = ["sam"]
"#;

/// How many messages and results wait for any app.
fn waiting_for_apps(receiving: &Receiving) -> u64 {
    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Status {});
    let Answer::Ok { result } = answer else {
        panic!("refused: {answer:?}");
    };
    let report = StatusReport::from_result(result).expect("a status");
    let totals = report.facts.totals.expect("root sees totals");
    totals.queue.expect("readable").waiting_events
}

#[test]
fn keeps_no_result_for_an_app_that_was_removed_with_a_send_queued() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving
        .signal
        .answer_next_submission(SubmissionAnswer::WaitRequested(Duration::from_mins(1)));
    agent
        .send(&scope, "c-1", "alex", "waits", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() == 1);
    // Past the answer, so that the part is queued again.
    thread::sleep(Duration::from_millis(300));

    receiving.base.write_settings(WITHOUT_AGENT);
    assert_eq!(told(&receiving, &Request::Reload {}), took_back(0, 1));

    assert_eq!(waiting_for_apps(&receiving), 0);
}

#[test]
fn keeps_no_result_for_a_removed_app_whose_send_ends_after_the_change() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving.signal.delay_submission_answers(LATE);
    agent
        .send(&scope, "c-1", "alex", "on its way", "")
        .expect("accepted");
    wait_until("the submission", || receiving.signal.submissions() == 1);

    receiving.base.write_settings(WITHOUT_AGENT);
    let told = told(&receiving, &Request::Reload {});

    assert_eq!(told.uncertain_sends.len(), 1);
    assert_eq!(waiting_for_apps(&receiving), 0);
}

#[test]
fn never_completes_a_line_of_a_removed_contact_that_was_partly_written() {
    let mut receiving = Receiving::start(AGENT_HAS_BOTH);
    let (mut app, _) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut app), (Vec::new(), Vec::new()));
    // Far more than the socket holds, so that the line stays half written while nothing is read.
    receiving.alex_writes(&"a".repeat(60_000));
    std::thread::sleep(Duration::from_millis(500));

    told(&receiving, &untrust());

    let taken = std::iter::from_fn(|| app.next_bytes()).flatten();
    assert!(!taken.into_iter().any(|byte| byte == b'\n'));
}

#[test]
fn hands_a_moved_chat_to_the_new_app_without_what_waited() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("old");
    let (mut agent, scope) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut agent).0, ["old"]);
    receiving.signal.set_reachable(false);
    let send = agent
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");

    assert_eq!(move_alex(&receiving), took_back(1, 1));

    assert!(agent.is_closed());
    let (mut terminal, _) = connected(&receiving, TERMINAL, "terminal");
    assert_eq!(replayed(&mut terminal), (Vec::new(), Vec::new()));
    let (mut agent, _) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut agent), (Vec::new(), stopped(&send)));
    receiving.signal.set_reachable(true);
    receiving.alex_writes("new");
    assert_eq!(terminal.message().text, "new");
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn sends_no_further_part_once_the_chat_has_moved() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving
        .signal
        .delay_submission_answers(Duration::from_millis(300));
    let text = "a".repeat(6_000);
    agent
        .send(&scope, "c-1", "alex", &text, "")
        .expect("accepted");
    wait_until("the first part", || receiving.signal.submissions() == 1);

    let told = move_alex(&receiving);

    assert_eq!((told.stopped_sends, told.uncertain_sends), (1, Vec::new()));
    let (mut agent, _) = connected(&receiving, AGENT, "agent");
    let result = agent.result();
    assert_eq!(
        (result.outcome, result.confirmed_parts),
        (Outcome::Failed, 1)
    );
    assert_eq!(receiving.signal.submissions(), 1);
}

#[test]
fn takes_back_at_start_what_a_stop_left_after_a_saved_change() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("old");
    let (mut agent, scope) = connected(&receiving, AGENT, "agent");
    receiving.signal.set_reachable(false);
    let send = agent
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");
    drop(agent);
    receiving.stop();
    // The chat's assignment is saved as gone, and the daemon stops before anything follows.
    let mut store = receiving.base.store();
    let link = link_of(&store);
    let mut routes = store.routes(link).expect("read");
    routes.keep_chats(|chat| chat != ALEX.into());
    store.save_routes(link, &routes).expect("saved");
    drop(store);
    receiving.base.write_settings(ALEX_MOVED);
    receiving.restart();

    let (mut agent, _) = connected(&receiving, AGENT, "agent");

    assert_eq!(replayed(&mut agent), (Vec::new(), stopped(&send)));
    receiving.signal.set_reachable(true);
    let (mut terminal, _) = connected(&receiving, TERMINAL, "terminal");
    assert_eq!(replayed(&mut terminal), (Vec::new(), Vec::new()));
}

#[test]
fn changes_nothing_for_settings_with_one_error_among_valid_entries() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("one");
    let (mut agent, scope) = connected(&receiving, AGENT, "agent");
    receiving.signal.set_reachable(false);
    agent
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");
    receiving.base.write_settings(&format!(
        "{ALEX_MOVED}\n[apps.other]\nuser_id = 504\nchats = [\"alex\", \"alex\"]\n"
    ));

    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Reload {});

    assert!(matches!(answer, Answer::Refused { .. }), "{answer:?}");
    // The connection that was open is still served.
    agent.health();
    drop(agent);
    let (mut agent, _) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut agent), (vec!["one".to_owned()], Vec::new()));
}

#[test]
fn leaves_waiting_work_alone_when_something_else_changes() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("one");
    let (mut agent, scope) = connected(&receiving, AGENT, "agent");
    receiving.signal.set_reachable(false);
    agent
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");
    receiving
        .base
        .write_settings(&format!("status_max_connections = 3\n{TWO_APPS}"));

    let (_client, answer) = asks(&receiving.base, &receiving.host, &Request::Reload {});

    assert_eq!(answer, Answer::done());
    drop(agent);
    let (mut agent, _) = connected(&receiving, AGENT, "agent");
    assert_eq!(replayed(&mut agent).0, ["one"]);
}

#[test]
fn takes_back_what_waits_when_a_contact_shows_a_new_identity() {
    let mut receiving = Receiving::start(TWO_APPS);
    let (mut agent, scope) = ready_to_send(&mut receiving);
    receiving.alex_writes("before");
    assert_eq!(agent.message().text, "before");
    receiving.signal.set_reachable(false);
    let send = agent
        .send(&scope, "c-1", "alex", "later", "")
        .expect("accepted");
    drop(agent);
    receiving.alex.change_identity();
    receiving
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);

    receiving.signal.set_reachable(true);
    receiving.alex_writes("after");

    let (mut agent, _) = connected(&receiving, AGENT, "agent");
    let (texts, mut results) = replayed(&mut agent);
    if results.is_empty() {
        let result = agent.result();
        results.push((result.send_id, result.outcome, result.reason));
    }
    assert_eq!(texts, Vec::<String>::new());
    let reason = Some("identity_changed".to_owned());
    assert_eq!(results, [(send, Outcome::Failed, reason)]);
    assert_eq!(receiving.signal.submissions(), 0);
}

#[test]
fn gives_nothing_old_to_another_contact_who_gets_the_same_name() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("old");
    let (mut agent, scope) = connected(&receiving, AGENT, "agent");
    receiving.signal.set_reachable(false);
    let send = agent
        .send(&scope, "c-1", "alex", "for the first alex", "")
        .expect("accepted");
    drop(agent);
    receiving.stop();
    let mut store = receiving.base.store();
    let link = link_of(&store);
    for account in [ALEX, SAM] {
        let _taken_back = store
            .remove_contact(link, FIRST_ACCOUNT, account, SystemTime::now())
            .expect("removed");
    }
    drop(store);
    let identity = receiving.sam.identity();
    approve(&receiving.base, &[(SAM, "alex", identity)]);
    receiving.restart();
    receiving.signal.set_reachable(true);

    let (mut agent, _) = connected(&receiving, AGENT, "agent");

    assert_eq!(replayed(&mut agent), (Vec::new(), stopped(&send)));
    receiving.sam_writes("new");
    assert_eq!(agent.message().text, "new");
    assert_eq!(receiving.signal.submissions(), 0);
}

/// The two apps have each other's chat.
const SWAPPED: &str = r#"
[apps.agent]
user_id = 502
chats = ["sam"]

[apps.terminal]
user_id = 503
chats = ["alex"]
"#;

/// Sam's chat has moved to the agent, once alex is no longer trusted.
const SAM_TO_AGENT: &str = r#"
[apps.agent]
user_id = 502
chats = ["sam"]

[apps.terminal]
user_id = 503
chats = []
"#;

#[test]
fn takes_back_a_full_queue_within_two_seconds() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.stop();
    // One app may hold its guaranteed quarter and the open half, which is 375 places.
    fill_waiting(&receiving.base, &[(ALEX, 375), (SAM, 125)]);
    leave_room_for(&receiving, 0);
    receiving.signal.set_reachable(false);
    receiving.restart();

    let began = Instant::now();
    let removed = told(&receiving, &untrust());
    let removing = began.elapsed();

    assert_eq!(removed, took_back(375, 100));
    assert!(removing < Duration::from_secs(2), "{removing:?}");

    receiving.base.write_settings(SAM_TO_AGENT);
    let began = Instant::now();
    let moved = told(&receiving, &Request::Reload {});
    let moving = began.elapsed();
    assert_eq!(moved, took_back(125, 0));
    assert!(moving < Duration::from_secs(2), "{moving:?}");
    let _shown = writeln!(stdout(), "removing {removing:?}, moving {moving:?}");
}

/// SC-001 and T019. Each change swaps the two chats while both directions have traffic.
#[test]
#[ignore = "1,000 changes take minutes; run by hand"]
fn hands_no_new_owner_anything_old_over_1_000_changes() {
    let clock = Moving::new();
    let mut receiving = Receiving::start_at(TWO_APPS, Arc::<Moving>::clone(&clock));
    drop(ready_to_send(&mut receiving));
    // Each change: who has alex's chat before it, and the settings that take it away.
    let turns = [(AGENT, "agent", SWAPPED), (TERMINAL, "terminal", TWO_APPS)];
    let mut made = [Vec::new(), Vec::new()];
    let mut longest = Duration::ZERO;
    for change in 0..1_000 {
        let turn = change % 2;
        let (user, name, next) = turns[turn];
        let (mut owner, scope) = connected(&receiving, user, name);
        let mut owed = Vec::new();
        loop {
            match owner.notification() {
                Notification::Delivery(result) => {
                    assert!(made[turn].contains(&result.send_id), "change {change}");
                    owed.push(result.event_id);
                }
                Notification::ReplayEnd {} => break,
                other => panic!("something old at change {change}: {other:?}"),
            }
        }
        for event in owed {
            owner.ack(&event).expect("taken over");
        }
        let text = format!("in {change}");
        receiving.alex_writes(&text);
        assert_eq!(owner.message().text, text);
        let send = owner
            .send(&scope, &format!("c-{change}"), "alex", "out", "")
            .expect("accepted");
        made[turn].push(send);

        receiving.base.write_settings(next);
        let began = Instant::now();
        let _taken_back = told(&receiving, &Request::Reload {});
        longest = longest.max(began.elapsed());
        // Keeps each app within its sends each minute.
        clock.move_on(Duration::from_secs(3));
    }
    let _shown = writeln!(stdout(), "longest change: {longest:?}");
    assert!(longest < Duration::from_secs(2), "{longest:?}");
}

const STOP_BASE: &str = "SIG_COMM_HANDOVER_FOLDER";
const STOP_CHANGE: &str = "SIG_COMM_HANDOVER_CHANGE";
const STOPS: u32 = 100;
/// Three changes of the data, so that a stop can fall between them.
const WAITING: u16 = 30;

/// The daemon's state on `base`, as a start makes it, which finishes what a stop left undone.
fn started(base: &Base) -> DaemonState {
    DaemonState::start(
        base.layout(),
        Arc::new(FakeHost::default()),
        Arc::new(SystemClock::new()),
        Warnings::default(),
        Vec::new(),
    )
}

/// Runs only in the processes started by the next test, which stops it at any moment.
#[test]
fn child_changes_trust_until_stopped() {
    let (Some(path), Ok(change)) = (std::env::var_os(STOP_BASE), std::env::var(STOP_CHANGE)) else {
        return;
    };
    let base = Base::existing(path.into());
    let mut state = started(&base);
    if change == "move" {
        base.write_settings(ALEX_MOVED);
        report("changing");
        let (reply, _answer) = oneshot::channel();
        state.handle(StateCommand::Reload(Vec::new(), reply));
    } else {
        report("changing");
        let (reply, _answer) = oneshot::channel();
        let name = Name::parse("alex").expect("a name");
        state.handle(StateCommand::Trust(TrustCommand::Untrust(name, reply)));
    }
    report("changed");
    thread::sleep(Duration::from_secs(10));
}

/// Trusts alex again, with texts and a send of the agent waiting for that chat.
fn prepare(base: &Base, round: u32) -> SendId {
    approve(base, &[(ALEX, "alex", an_identity())]);
    base.write_settings(TWO_APPS);
    drop(started(base));
    fill_waiting(base, &[(ALEX, WAITING)]);
    let mut store = base.store();
    let link = link_of(&store);
    let approval = store
        .contact(link, ALEX)
        .expect("read")
        .expect("alex")
        .approval;
    let routes = store.routes(link).expect("read");
    let agent = Name::parse("agent").expect("a name");
    let scope = routes.binding(&agent).expect("bound").scope.clone();
    let assignment = routes.assignment_of(ALEX.into()).expect("assigned").id;
    let mut id = [0x70; 16];
    id[..4].copy_from_slice(&round.to_be_bytes());
    let texts = [Part::plain(
        TextMessage::new("later".to_owned()).expect("a text"),
    )];
    let asked = Asked {
        chat: Name::parse("alex").expect("a name"),
        text: "later".to_owned(),
        format: TextFormat::Plain,
        quote_id: None,
        lifetime: Duration::from_hours(1),
    };
    let client_id = ClientId::parse(&format!("c-{round}")).expect("an id");
    let request = AppSend {
        scope: &scope,
        client_id: &client_id,
        asked: &asked,
        quoted: None,
        assignment,
        send: NewSend {
            id: SendId::from_bytes(id),
            event: EventId::from_bytes(id),
            approval,
            chat: ALEX.into(),
            expires: SystemTime::now() + Duration::from_hours(1),
            parts: &texts,
            members: &[],
        },
    };
    store
        .accept_app_send(
            link,
            &request,
            std::slice::from_ref(&scope),
            SystemTime::now(),
            true,
        )
        .expect("accepted");
    SendId::from_bytes(id)
}

/// Whether the change has been saved, how many texts still wait and whether the send has ended.
fn observed(base: &Base, change: &str, send: SendId) -> (bool, usize, bool) {
    let store = base.store();
    let link = link_of(&store);
    let is_saved = if change == "move" {
        let routes = store.routes(link).expect("read");
        routes
            .assignment_of(ALEX.into())
            .is_some_and(|found| found.app.as_str() == "terminal")
    } else {
        store.contact(link, ALEX).expect("read").is_none()
    };
    let waiting = store.waiting_sizes(link).expect("read").len();
    let has_ended = store.send_result(send).expect("read").is_some();
    (is_saved, waiting, has_ended)
}

/// FR-001: a stop at any moment leaves the data as before the change, or one start makes it all
/// that the change says.
#[test]
fn is_wholly_before_or_after_a_change_through_100_forced_stops() {
    let (base, _host) = installed(TWO_APPS);
    let (mut before, mut after) = (0, 0);
    for round in 0..STOPS {
        let send = prepare(&base, round);
        let change = if round.is_multiple_of(2) {
            "move"
        } else {
            "untrust"
        };
        let mut child = run_again("child_changes_trust_until_stopped")
            .env(STOP_BASE, base.path())
            .env(STOP_CHANGE, change)
            .stdout(Stdio::piped())
            .spawn()
            .expect("the child starts");
        let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
        assert!(
            lines.any(|line| line.expect("readable") == "changing"),
            "the child ended early"
        );
        thread::sleep(Duration::from_micros(u64::from(round) * 997 % 40_000));
        child.kill().expect("stopped");
        child.wait().expect("ended");

        let (is_saved, waiting, has_ended) = observed(&base, change, send);
        if is_saved {
            after += 1;
        } else {
            before += 1;
            assert_eq!(
                (waiting, has_ended),
                (usize::from(WAITING), false),
                "{round}"
            );
        }
        // The settings on the disk are the ones the change was made with.
        drop(started(&base));
        let (_, waiting, has_ended) = observed(&base, change, send);
        let is_applied = is_saved || change == "move";
        let expected = if is_applied {
            (0, true)
        } else {
            (usize::from(WAITING), false)
        };
        assert_eq!((waiting, has_ended), expected, "{change} {round}");
        if !is_applied {
            // Out of the way of the next round.
            let mut store = base.store();
            let link = link_of(&store);
            let _taken_back = store
                .remove_contact(link, FIRST_ACCOUNT, ALEX, SystemTime::now())
                .expect("removed");
        }
    }
    let _shown = writeln!(
        stdout(),
        "{before} stopped before the change, {after} after it"
    );
    assert!(before > 0 && after > 0, "{before} before, {after} after");
}

#[test]
fn keeps_what_waits_and_the_chats_app_through_a_rename() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_agent("waits");
    let layout = receiving.base.layout();
    let (mut agent, hello) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    let waiting = agent.message();
    receiving.signal.set_reachable(false);
    receiving.signal.drop_connection();
    let queued = agent
        .send(&hello.scope_id, "c-1", "alex", "queued", "")
        .expect("accepted");
    drop(agent);

    // Both names are in the file while it changes, so that a restart at any point finds one.
    receiving
        .base
        .write_settings(&TWO_APPS.replace("\"alex\"", "\"alex\", \"alexa\""));
    receiving.restart();
    let rename = Request::Rename {
        alias: "alex".to_owned(),
        new_alias: "alexa".to_owned(),
    };
    let (_client, renamed) = asks(&receiving.base, &receiving.host, &rename);
    assert_eq!(renamed, Answer::done());
    receiving.restart();
    receiving
        .base
        .write_settings(&TWO_APPS.replace("\"alex\"", "\"alexa\""));
    // Nothing is taken back, so there is nothing to tell.
    let (_client, reloaded) = asks(&receiving.base, &receiving.host, &Request::Reload {});
    assert_eq!(reloaded, Answer::done());
    let (mut agent, hello) = introduced(&layout, &receiving.host, AGENT, "agent", None);
    let replayed = agent.message();
    assert_eq!(replayed.event_id, waiting.event_id);
    assert_eq!(replayed.chat, "alexa");
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    receiving.signal.set_reachable(true);
    let delivery = agent.delivery();
    assert_eq!(delivery.send_id, queued);
    assert_eq!(delivery.outcome, Outcome::Sent);
    // An app that lost the answer learns the same send ID, so it has no reason to send again.
    let repeat = agent.send(&hello.scope_id, "c-1", "alex", "queued", "");
    assert_eq!(repeat, Ok(queued));
    let old = agent.send(&hello.scope_id, "c-2", "alex", "hi", "");
    assert_eq!(old, Err("denied_chat"));
    assert!(
        agent
            .send(&hello.scope_id, "c-3", "alexa", "hi", "")
            .is_ok()
    );
}

/// TR-6: what was sent before a chat moved is not for the app that has it now, also while it still
/// waits at Signal for room.
#[test]
fn passes_nothing_sent_before_a_chat_moved_on_to_the_app_that_has_it_now() {
    for waits_through in ["the reload", "a reconnect", "a restart"] {
        let mut receiving = Receiving::start(TWO_APPS);
        receiving.stop();
        // The agent's part of the room is used up.
        fill_waiting(&receiving.base, &[(ALEX, 375), (SAM, 125)]);
        receiving.restart();
        let _agent = receiving.introduced(AGENT, "agent", None);
        support::set(&receiving.host.caller, sig_comm_core::host::Caller::User(0));
        let envelope = receiving.alex.writes(&Written::text("before"));
        receiving.signal.send(&envelope);
        wait_until("the message to wait for room", || {
            let warnings = receiving.daemon().status().warnings;
            warnings
                .iter()
                .any(|warning| warning.contains("waiting messages is full"))
        });
        let before = receiving.signal.acknowledged();

        match waits_through {
            "the reload" => {
                move_alex(&receiving);
            }
            "a reconnect" => {
                receiving.signal.set_reachable(false);
                move_alex(&receiving);
                receiving.signal.set_reachable(true);
            }
            _ => {
                receiving.stop();
                receiving.base.write_settings(ALEX_MOVED);
                receiving.restart();
            }
        }

        wait_until("the message to be dealt with", || {
            receiving.signal.acknowledged() > before
        });
        let listener = receiving.introduced(TERMINAL, "terminal", Some("alex"));
        receiving.alex_writes("after");
        drop(listener);
        let (mut terminal, _) = connected(&receiving, TERMINAL, "terminal");
        let (texts, _) = replayed(&mut terminal);
        assert_eq!(texts, ["after"], "waits through {waits_through}");
        // Counted with the 500 that waited in the queues and went with the move.
        drop(terminal);
        receiving.stop();
        let discards = receiving.base.store().discards().expect("read");
        let withdrawn = discards
            .iter()
            .find(|discard| discard.reason == DiscardReason::Withdrawn)
            .map(|discard| discard.count);
        assert_eq!(withdrawn, Some(501), "waits through {waits_through}");
    }
}

/// Signal's time says what was sent first, also when this computer's clock is somewhat off.
#[test]
fn goes_by_signals_time_to_tell_what_was_sent_before_a_move() {
    for is_computer_ahead in [true, false] {
        let ahead = Moving::new();
        ahead.move_on(Duration::from_secs(30));
        let true_time: Arc<dyn Clock> = Arc::new(SystemClock::new());
        let (computer, signals): (Arc<dyn Clock>, _) = if is_computer_ahead {
            (ahead, true_time)
        } else {
            (true_time, ahead)
        };
        let mut receiving = Receiving::start_against(TWO_APPS, computer, signals);
        receiving.signal.set_reachable(false);
        let envelope = receiving.alex.writes(&Written::text("before"));
        receiving.signal.send(&envelope);
        receiving.base.write_settings(ALEX_MOVED);
        let reload = Request::Reload {};
        let (_client, answer) = asks(&receiving.base, &receiving.host, &reload);
        assert_eq!(answer, Answer::done());
        thread::sleep(Duration::from_millis(20));
        let envelope = receiving.alex.writes(&Written::text("after"));
        receiving.signal.send(&envelope);
        let before = receiving.signal.acknowledged();

        let listener = receiving.introduced(TERMINAL, "terminal", None);
        receiving.signal.set_reachable(true);

        wait_until("both messages to be dealt with", || {
            receiving.signal.acknowledged() >= before + 2
        });
        drop(listener);
        let (mut terminal, _) = connected(&receiving, TERMINAL, "terminal");
        let (texts, _) = replayed(&mut terminal);
        assert_eq!(texts, ["after"], "computer ahead: {is_computer_ahead}");
    }
}

/// A clock put back since Signal told the time must not put the time of a move back with it.
#[test]
fn passes_nothing_on_when_the_clock_was_put_back_before_a_move() {
    let computer = Moving::new();
    let signals: Arc<dyn Clock> = Arc::new(SystemClock::new());
    let clock: Arc<dyn Clock> = Arc::<Moving>::clone(&computer);
    let mut receiving = Receiving::start_against(TWO_APPS, clock, signals);
    // Signal tells the time again while the computer's clock is an hour ahead.
    receiving.signal.set_reachable(false);
    computer.sleep_through(Duration::from_secs(3600));
    receiving.signal.set_reachable(true);
    wait_until("another connection", || receiving.signal.is_connected());
    receiving.sam_writes("on that connection");
    receiving.signal.set_reachable(false);
    let envelope = receiving.alex.writes(&Written::text("before"));
    receiving.signal.send(&envelope);
    computer.set_right();
    thread::sleep(Duration::from_millis(20));
    receiving.base.write_settings(ALEX_MOVED);
    let reload = Request::Reload {};
    let (_client, answer) = asks(&receiving.base, &receiving.host, &reload);
    // Sam's message moves too, and goes with the move.
    assert!(matches!(answer, Answer::Ok { .. }), "{answer:?}");
    let before = receiving.signal.acknowledged();

    receiving.signal.set_reachable(true);

    wait_until("the message to be dealt with", || {
        receiving.signal.acknowledged() > before
    });
    let (mut terminal, _) = connected(&receiving, TERMINAL, "terminal");
    let (texts, _) = replayed(&mut terminal);
    assert_eq!(texts, [""; 0]);
}
