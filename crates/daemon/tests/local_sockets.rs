//! Who can reach the daemon's sockets, what each is answered and how long it is waited for.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::io::Read;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::client::{ClientError, connect_to_daemon};
use sig_comm_contract::control::Answer;
use sig_comm_contract::notification::Connection;
use sig_comm_contract::notification::Notification;
use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault, ROOT_USER};
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_platform::private_files::effective_user_id;
use support::apps::{
    AGENT, App, TERMINAL, TWO_APPS, installed, refusal_of, status_of, wait_until, welcome,
};
use support::{Base, FakeHost, RunningDaemon, set, surroundings};

/// Short enough to wait for in a test.
const SOON: Duration = Duration::from_millis(500);

fn short_limits() -> AppLimits {
    AppLimits {
        hello_time: SOON,
        stall_time: SOON,
        status_time: SOON,
        ..AppLimits::default()
    }
}

fn daemon_within(base: &Base, host: &Arc<FakeHost>, limits: AppLimits) -> RunningDaemon {
    let surroundings = surroundings(Arc::<FakeHost>::clone(host));
    RunningDaemon::start_within(base, surroundings, limits)
}

fn reload(daemon: &RunningDaemon, host: &FakeHost) -> Answer {
    set(&host.caller, Caller::User(ROOT_USER));
    daemon.reload()
}

#[test]
fn opens_the_sockets_to_the_configured_accounts_alone() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mode = |path| {
        let metadata = fs::symlink_metadata(path).expect("metadata");
        metadata.permissions().mode() & 0o777
    };
    let layout = base.layout();

    assert_eq!(mode(layout.run_folder()), 0o700);
    assert_eq!(mode(layout.control_socket()), 0o600);
    assert_eq!(mode(layout.app_socket()), 0o666);
    assert_eq!(mode(layout.status_socket()), 0o666);
    let let_in = host.let_in.lock().expect("unpoisoned").clone();
    assert_eq!(let_in, ["user502", "user503"]);
}

/// The computer as a program sees it when something else answers the daemon's socket.
struct SomeoneElseAnswers;

impl HostSystem for SomeoneElseAnswers {
    fn disk_encryption(&self) -> DiskEncryption {
        DiskEncryption::Unknown
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        Caller::User(effective_user_id().wrapping_add(1))
    }

    fn account(&self, _user_id: u32) -> Account {
        Account::Unknown
    }

    fn open_protected_file(&self, _path: &std::path::Path) -> Result<fs::File, ProtectionFault> {
        Err(ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        true
    }
}

#[test]
fn an_app_sends_nothing_to_a_daemon_that_is_not_one() {
    let base = Base::new();
    let layout = base.layout();
    fs::create_dir_all(layout.run_folder()).expect("a run folder");
    let listener = UnixListener::bind(layout.app_socket()).expect("bound");
    let received = thread::spawn(move || {
        let (mut connection, _) = listener.accept().expect("accepted");
        let mut bytes = Vec::new();
        connection.read_to_end(&mut bytes).expect("read");
        bytes
    });

    let refused = connect_to_daemon(
        &layout.app_socket(),
        effective_user_id(),
        &SomeoneElseAnswers,
    );

    assert_eq!(refused.map(|_| ()), Err(ClientError::NotTheDaemon));
    assert_eq!(received.join().expect("read"), b"");
}

#[test]
fn welcomes_the_app_of_the_callers_account() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();
    let mut agent = App::connect(&layout, &host, AGENT);

    let welcome = agent.introduce("agent");

    assert_eq!(welcome.version, 1);
    assert_eq!(welcome.scope_id.len(), 32);
    assert!(welcome.health.ready);
    assert_eq!(welcome.health.daemon_version, env!("CARGO_PKG_VERSION"));
    wait_until("the connection to Signal", || {
        agent.health().health.connection == Connection::Connected
    });
}

#[test]
fn hears_nothing_from_an_account_that_has_no_app() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut stranger = App::connect(&base.layout(), &host, 999);

    assert!(stranger.hello("agent").is_none());
}

#[test]
fn closes_a_connection_that_does_not_introduce_itself_in_time() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = daemon_within(&base, &host, short_limits());
    let mut silent = App::connect(&base.layout(), &host, AGENT);
    let started = Instant::now();

    assert!(silent.is_closed());

    assert!(started.elapsed() >= SOON, "not before the time is up");
}

#[test]
fn keeps_eight_introductions_waiting_and_no_more() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();
    let mut waiting: Vec<App> = (0..8)
        .map(|_| App::connect(&layout, &host, AGENT))
        .collect();

    let mut ninth = App::connect(&layout, &host, AGENT);
    assert!(ninth.is_closed());

    // One that introduces itself makes room, and is served like any other.
    let _welcome = waiting[0].introduce("agent");
    let mut next = App::connect(&layout, &host, TERMINAL);
    let _welcome = next.introduce("terminal");
}

#[test]
fn closes_a_connection_that_does_not_finish_a_line() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = daemon_within(&base, &host, short_limits());
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");
    // An app that has introduced itself may be quiet for as long as it likes.
    thread::sleep(SOON * 2);
    let _health = agent.health();
    let started = Instant::now();

    agent.write(b"{\"jsonrpc\":");

    assert!(agent.is_closed());
    assert!(started.elapsed() >= SOON);
}

#[test]
fn closes_a_connection_whose_line_is_too_long() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");
    assert_eq!(agent.notification(), Notification::ReplayEnd {});

    // The daemon may hang up before the last of it is written.
    agent.write(&vec![b' '; 1_048_577]);

    assert_eq!(refusal_of(agent.next()), "line_too_long");
    assert!(agent.is_closed());
}

#[test]
fn answers_a_burst_of_requests_in_order_with_few_of_them_waiting() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&base.layout(), &host, AGENT);
    let _welcome = agent.introduce("agent");
    assert_eq!(agent.notification(), Notification::ReplayEnd {});
    let burst = (100..140).fold(String::new(), |mut burst, id| {
        let request = writeln!(
            burst,
            r#"{{"jsonrpc":"2.0","id":{id},"method":"health","params":{{}}}}"#
        );
        request.expect("written");
        burst
    });

    agent.write(burst.as_bytes());

    for id in 100..140 {
        let line = agent.next_bytes().expect("answered");
        let line = String::from_utf8(line).expect("text");
        assert!(line.contains(&format!("\"id\":{id},")), "{line}");
    }
}

#[test]
fn opens_a_connection_for_one_chat_of_the_app_alone() {
    let (base, host) = installed(TWO_APPS);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();

    let mut own = App::connect(&layout, &host, AGENT);
    let _welcome = welcome(own.hello_for("agent", "alex"));
    drop(own);

    // Another app's chat and one that nobody has are answered alike.
    for chat in ["sam", "blake"] {
        let mut agent = App::connect(&layout, &host, AGENT);
        let line = agent.hello_for("agent", chat);
        assert_eq!(refusal_of(line), "denied_chat", "{chat}");
        assert!(agent.is_closed());
    }
}

#[test]
fn refuses_settings_that_name_an_untrusted_chat_or_repeat_one_within_an_app() {
    let (base, host) = installed(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    for (settings, named) in [
        (
            TWO_APPS.replace(r#"["sam"]"#, r#"["blake"]"#),
            "apps.terminal.chats",
        ),
        (
            TWO_APPS.replace(r#"["sam"]"#, r#"["sam", "sam"]"#),
            "apps.terminal.chats",
        ),
    ] {
        base.write_settings(&settings);

        let answer = reload(&daemon, &host);

        match answer {
            Answer::Refused { reason, .. } => assert!(reason.contains(named), "{reason}"),
            other => panic!("not refused: {other:?}"),
        }
        let mut terminal = App::connect(&base.layout(), &host, TERMINAL);
        let _welcome = welcome(terminal.hello_for("terminal", "sam"));
    }
}

#[test]
fn keeps_each_scope_and_assignment_across_an_unchanged_reload() {
    let (base, host) = installed(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();
    let mut agent = App::connect(&layout, &host, AGENT);
    let before = welcome(agent.hello_for("agent", "alex")).scope_id;

    assert_eq!(reload(&daemon, &host), Answer::done());

    // The connection for that one chat goes on, so neither scope nor assignment changed.
    assert_eq!(agent.health().health.waiting_events, 0);
    drop(agent);
    drop(daemon);
    let _restarted = RunningDaemon::start(&base, Arc::clone(&host));
    let mut agent = App::connect(&layout, &host, AGENT);
    assert_eq!(agent.introduce("agent").scope_id, before);
}

#[test]
fn ends_a_connection_for_a_chat_that_moves_to_another_app() {
    let (base, host) = installed(TWO_APPS);
    let daemon = RunningDaemon::start(&base, Arc::clone(&host));
    let layout = base.layout();
    let mut agent = App::connect(&layout, &host, AGENT);
    let _welcome = welcome(agent.hello_for("agent", "alex"));
    base.write_settings(
        &TWO_APPS
            .replace(r#"["alex"]"#, "[]")
            .replace(r#"["sam"]"#, r#"["sam", "alex"]"#),
    );

    assert_eq!(reload(&daemon, &host), Answer::done());

    assert!(agent.is_closed());
}

#[test]
fn answers_status_once_to_each_who_may_have_it() {
    let (base, host) = installed(TWO_APPS);
    host.administrators.lock().expect("unpoisoned").push(600);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));

    for user_id in [ROOT_USER, AGENT, TERMINAL, 600] {
        let status = status_of(&base, &host, user_id).expect("answered");
        assert!(status.ready, "{user_id}");
    }
    assert_eq!(status_of(&base, &host, 999), None);
}

#[test]
fn answers_only_root_while_no_settings_are_in_force() {
    let base = Base::new();
    let host: Arc<FakeHost> = Arc::default();
    host.administrators.lock().expect("unpoisoned").push(600);
    let _daemon = RunningDaemon::start(&base, Arc::clone(&host));

    let status = status_of(&base, &host, ROOT_USER).expect("answered");

    assert!(!status.ready);
    for user_id in [AGENT, 600, effective_user_id().max(1)] {
        assert_eq!(status_of(&base, &host, user_id), None, "{user_id}");
    }
}

#[test]
fn turns_away_status_callers_beyond_the_number_allowed_and_slow_answers() {
    let (base, host) = installed(TWO_APPS);
    host.administrators.lock().expect("unpoisoned").push(600);
    let daemon = daemon_within(&base, &host, short_limits());
    base.write_settings(&format!("status_max_connections = 1\n{TWO_APPS}"));
    // The lower limit holds from the next caller on.
    assert_eq!(reload(&daemon, &host), Answer::done());
    set(&host.account_delay, SOON * 3);
    set(&host.caller, Caller::User(600));
    let socket = base.layout().status_socket();
    let started = Instant::now();
    let mut first = App::open(&socket);
    let mut second = App::open(&socket);

    assert!(second.is_closed());
    assert!(started.elapsed() < SOON, "turned away at once");
    assert!(first.is_closed(), "given up without an answer");
    assert!(started.elapsed() >= SOON);
}
