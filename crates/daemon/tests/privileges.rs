#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::{BufRead, BufReader};
use std::process::{Command as Program, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use sig_comm_contract::control::{Answer, Details, Request, parse};
use sig_comm_core::health::Warnings;
use sig_comm_core::host::Caller;
use sig_comm_core::limits::{CONTROL_LINE_BYTES, STATE_QUEUE_LENGTH};
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::withdrawal::Withdrawn;
use sig_comm_daemon::control_socket::{
    ControlHandler, ControlLimits, Outcome, bind_control_socket, serve_control,
};
use sig_comm_daemon::serve::{DaemonHandler, StateCommand};
use sig_comm_daemon::state::{DaemonState, Reloaded};
use sig_comm_daemon::state_thread::{StateQueue, Worker};
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_signal::simulation::SimulatedSignal;
use support::{Base, FakeHost, set};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::net::UnixStream;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

/// Answers `status` at once and asks for confirmation before `reload`.
#[derive(Default)]
struct Scripted {
    facts_revision: Arc<AtomicU32>,
    handled: Arc<AtomicU32>,
    applied: Arc<AtomicU32>,
}

impl ControlHandler for Scripted {
    fn handle(&self, request: Request) -> impl Future<Output = Outcome> + Send {
        self.handled.fetch_add(1, Ordering::SeqCst);
        std::future::ready(self.outcome_of(&request))
    }
}

impl Scripted {
    fn outcome_of(&self, request: &Request) -> Outcome {
        if *request == (Request::Status {}) {
            return Outcome::Answer(ok());
        }
        let revision = Arc::clone(&self.facts_revision);
        let applied = Arc::clone(&self.applied);
        let shown = revision.load(Ordering::SeqCst);
        Outcome::confirm(Details::from(shown), move || {
            std::future::ready(if revision.load(Ordering::SeqCst) == shown {
                applied.fetch_add(1, Ordering::SeqCst);
                ok()
            } else {
                refused("facts changed")
            })
        })
    }
}

fn ok() -> Answer {
    Answer::done()
}

fn refused(reason: &str) -> Answer {
    Answer::Refused {
        reason: reason.to_owned(),
        next_step: String::new(),
    }
}

struct Server {
    base: Base,
    host: Arc<FakeHost>,
    handler: Arc<Scripted>,
    stop: watch::Sender<bool>,
}

fn server() -> Server {
    let base = Base::new();
    let host = Arc::new(FakeHost::default());
    let handler = Arc::new(Scripted::default());
    let (stop, stopping) = watch::channel(false);
    std::fs::create_dir(base.layout().run_folder()).expect("run folder");
    let listener = bind_control_socket(&base.layout().control_socket()).expect("bound");
    tokio::spawn(serve_control(
        listener,
        Arc::clone(&host) as Arc<_>,
        Arc::clone(&handler),
        ControlLimits::default(),
        stopping,
    ));
    Server {
        base,
        host,
        handler,
        stop,
    }
}

struct Peer(tokio::io::BufReader<UnixStream>);

impl Server {
    async fn connect(&self) -> Peer {
        let stream = UnixStream::connect(self.base.layout().control_socket())
            .await
            .expect("connected");
        Peer(tokio::io::BufReader::new(stream))
    }
}

impl Peer {
    async fn send(&mut self, text: &str) {
        // The daemon may refuse and close before everything is written.
        let _closed_early = self.0.get_mut().write_all(text.as_bytes()).await;
        let _closed_early = self.0.get_mut().write_all(b"\n").await;
    }

    /// The next answer, or nothing once the daemon has closed the connection.
    async fn answer(&mut self) -> Option<Answer> {
        let mut line = String::new();
        match self.0.read_line(&mut line).await {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(parse(line.trim_end().as_bytes()).expect("an answer")),
        }
    }

    /// Asks for a reload and returns the token to confirm it with.
    async fn token(&mut self) -> String {
        self.send(r#"{"command":"reload"}"#).await;
        match self.answer().await {
            Some(Answer::Confirm { token, .. }) => token,
            other => panic!("no confirmation asked: {other:?}"),
        }
    }

    async fn confirm(&mut self, token: &str, accepted: bool) -> Option<Answer> {
        self.send(&format!(r#"{{"token":"{token}","accepted":{accepted}}}"#))
            .await;
        self.answer().await
    }
}

const STATUS: &str = r#"{"command":"status"}"#;

fn reason(answer: Option<Answer>) -> String {
    match answer {
        Some(Answer::Refused { reason, .. }) => reason,
        other => panic!("not refused: {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn serves_four_connections_at_once_and_refuses_the_fifth() {
    let server = server();
    let mut waiting = Vec::new();
    for _ in 0..4 {
        waiting.push(server.connect().await);
    }
    let mut fifth = server.connect().await;
    assert!(reason(fifth.answer().await).contains("busy"));
    assert_eq!(fifth.answer().await, None);

    let mut first = waiting.remove(0);
    first.send(STATUS).await;
    assert_eq!(first.answer().await, Some(ok()));
    assert_eq!(first.answer().await, None);
    let mut next = server.connect().await;
    next.send(STATUS).await;
    assert_eq!(next.answer().await, Some(ok()));
}

#[tokio::test(start_paused = true)]
async fn reads_a_request_of_exactly_the_size_limit_and_no_larger() {
    let server = server();
    let request = |bytes: usize| {
        let padding = " ".repeat(bytes - STATUS.len());
        format!("{}{padding}}}", STATUS.trim_end_matches('}'))
    };
    let mut largest = server.connect().await;
    largest.send(&request(CONTROL_LINE_BYTES)).await;
    assert_eq!(largest.answer().await, Some(ok()));

    let mut too_large = server.connect().await;
    too_large.send(&request(CONTROL_LINE_BYTES + 1)).await;
    assert!(reason(too_large.answer().await).contains("too large"));
    assert_eq!(server.handler.handled.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn gives_five_seconds_to_send_a_request() {
    let server = server();
    let mut silent = server.connect().await;
    let connected = Instant::now();
    assert_eq!(silent.answer().await, None);
    let waited = connected.elapsed();
    assert!(
        waited >= Duration::from_secs(5) && waited < Duration::from_secs(6),
        "{waited:?}"
    );

    let mut slow = server.connect().await;
    sleep(Duration::from_millis(4_900)).await;
    slow.send(STATUS).await;
    assert_eq!(slow.answer().await, Some(ok()));
}

#[tokio::test(start_paused = true)]
async fn gives_five_minutes_to_confirm() {
    let server = server();
    let mut in_time = server.connect().await;
    let token = in_time.token().await;
    sleep(Duration::from_secs(299)).await;
    assert_eq!(in_time.confirm(&token, true).await, Some(ok()));

    let mut late = server.connect().await;
    let token = late.token().await;
    sleep(Duration::from_secs(301)).await;
    assert_eq!(late.confirm(&token, true).await, None);
    assert_eq!(server.handler.applied.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn applies_only_a_confirmation_that_matches_what_was_shown() {
    let server = server();

    let mut wrong = server.connect().await;
    wrong.token().await;
    assert!(reason(wrong.confirm("0000", true).await).contains("confirmation"));

    let mut declined = server.connect().await;
    let token = declined.token().await;
    assert!(reason(declined.confirm(&token, false).await).contains("declined"));

    let mut stale = server.connect().await;
    let token = stale.token().await;
    server.handler.facts_revision.fetch_add(1, Ordering::SeqCst);
    assert_eq!(reason(stale.confirm(&token, true).await), "facts changed");

    let mut used = server.connect().await;
    let spent = used.token().await;
    assert_eq!(used.confirm(&spent, true).await, Some(ok()));
    assert_eq!(
        used.confirm(&spent, true).await,
        None,
        "the connection is finished"
    );
    let mut reused = server.connect().await;
    assert_ne!(reused.token().await, spent);
    assert!(reason(reused.confirm(&spent, true).await).contains("confirmation"));

    let mut repeated = server.connect().await;
    let token = repeated.token().await;
    repeated
        .send(&format!(
            r#"{{"token":"{token}","accepted":false,"accepted":true}}"#
        ))
        .await;
    assert!(reason(repeated.answer().await).contains("request"));

    assert_eq!(server.handler.applied.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn handles_nothing_for_anyone_but_root() {
    let server = server();
    for caller in [Caller::User(501), Caller::Unknown] {
        set(&server.host.caller, caller);
        let mut peer = server.connect().await;
        peer.send(STATUS).await;
        assert_eq!(peer.answer().await, None, "{caller:?}");
    }
    assert_eq!(server.handler.handled.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn refuses_commands_while_stopping() {
    let server = server();
    let mut connected = server.connect().await;
    sleep(Duration::from_millis(10)).await;
    server.stop.send(true).expect("the server is listening");
    connected.send(STATUS).await;
    assert!(reason(connected.answer().await).contains("stopping"));
    assert_eq!(server.handler.handled.load(Ordering::SeqCst), 0);
}

struct Gate(mpsc::Receiver<()>);

impl Worker for Gate {
    type Command = StateCommand;

    fn handle(&mut self, _command: StateCommand) {
        let _opened_or_gone = self.0.recv();
    }
}

#[tokio::test]
async fn answers_busy_at_once_when_the_state_queue_is_full() {
    let (open, gate) = mpsc::channel();
    let (queue, _thread) = StateQueue::start(Gate(gate)).expect("a thread");
    let signal = Arc::new(SimulatedSignal::new(std::time::SystemTime::now));
    let handler = DaemonHandler::new(queue.clone(), signal, tokio::sync::watch::channel(false).1);
    let unanswered = || StateCommand::Status(tokio::sync::oneshot::channel().0);
    for _ in 0..=STATE_QUEUE_LENGTH {
        while queue.submit(unanswered()).is_err() {
            thread::yield_now();
        }
    }

    let outcome = handler.handle(Request::Reload {}).await;

    let Outcome::Answer(answer) = outcome else {
        panic!("asked for confirmation");
    };
    assert!(reason(Some(answer)).contains("busy"));
    drop(open);
}

const FIRST: &str =
    "data_budget_mb = 40\nsender_messages_per_minute = 10\nstatus_max_connections = 2\n";
const SECOND: &str =
    "data_budget_mb = 60\nsender_messages_per_minute = 30\nstatus_max_connections = 8\n";

fn values(state: &DaemonState) -> (u64, u32, u32) {
    let settings = state.settings().expect("settings in force");
    (
        settings.data_budget_bytes(),
        settings.sender_messages_per_minute(),
        settings.status_max_connections(),
    )
}

fn start_state(base: &Base) -> DaemonState {
    let host = Arc::new(FakeHost::default());
    DaemonState::start(
        base.layout(),
        host,
        Arc::new(SystemClock::new()),
        Warnings::default(),
        Vec::new(),
    )
}

#[test]
fn applies_a_whole_valid_change_and_nothing_of_an_invalid_one() {
    let base = Base::new();
    base.write_settings(FIRST);
    let mut state = start_state(&base);
    assert_eq!(values(&state), (40_000_000, 10, 2));

    base.write_settings(&format!("{SECOND}[apps.agent]\nuser_id = 0\nunknown = 1\n"));
    assert!(state.reload(&[]).is_err());
    assert_eq!(values(&state), (40_000_000, 10, 2));

    base.write_settings("data_budget_mb = 4\nsender_messages_per_minute = 30\n");
    assert_eq!(state.reload(&[]), Err(BlockReason::DataBudgetTooSmall));
    assert_eq!(values(&state), (40_000_000, 10, 2));

    base.write_settings(SECOND);
    assert_eq!(state.reload(&[]), Ok(Reloaded::Done(Withdrawn::default())));
    assert_eq!(values(&state), (60_000_000, 30, 8));
}

#[test]
fn does_not_create_data_until_the_settings_can_be_used() {
    let base = Base::new();
    base.write_settings("unknown = 1\n");
    let mut state = start_state(&base);
    assert!(state.settings().is_none());
    assert!(!base.layout().data_folder().join("sig-comm.db").exists());

    base.write_settings("");
    assert_eq!(state.reload(&[]), Ok(Reloaded::Done(Withdrawn::default())));
    assert!(base.layout().data_folder().join("sig-comm.db").exists());
}

const RELOAD_BASE: &str = "SIG_COMM_RELOAD_BASE";

/// Runs only in the processes started by the next test, which stops it during a reload.
#[test]
fn child_reloads_until_stopped() {
    let Some(path) = std::env::var_os(RELOAD_BASE) else {
        return;
    };
    let base = Base::existing(path.into());
    let mut state = start_state(&base);
    for round in 0..1_000_u32 {
        base.write_settings(if round.is_multiple_of(2) {
            SECOND
        } else {
            FIRST
        });
        state.reload(&[]).expect("applied");
        support::report(&format!("reloaded {round}"));
    }
}

#[test]
fn shows_old_or_new_settings_after_a_hundred_interrupted_reloads() {
    let base = Base::new();
    for stop in 0..100_u64 {
        base.write_settings(FIRST);
        let mut child = Program::new(std::env::current_exe().expect("the test program"))
            .args([
                "child_reloads_until_stopped",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(RELOAD_BASE, base.path())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the child starts");
        // Read until the child is stopped, so that it is still reloading when that happens.
        let mut lines = BufReader::new(child.stdout.take().expect("piped")).lines();
        let wanted = format!("reloaded {}", stop % 3);
        let reached = lines
            .by_ref()
            .map_while(Result::ok)
            .any(|line| line == wanted);
        assert!(reached, "the child ended early");
        thread::sleep(Duration::from_micros(stop * 97 % 4_000));
        child.kill().expect("stopped");
        child.wait().expect("ended");
        drop(lines);

        let state = start_state(&base);
        let found = values(&state);
        assert!(
            found == (40_000_000, 10, 2) || found == (60_000_000, 30, 8),
            "a mix of settings: {found:?}"
        );
    }
}
