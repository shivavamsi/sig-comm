#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::BorrowedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, JoinHandle};

use sig_comm_cli::commands::Outcome;
use sig_comm_cli::commands::link;
use sig_comm_cli::terminal::Terminal;
use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Details, to_line};
use sig_comm_contract::link::{LinkDetails, LinkResult, Retirement};
use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault};

const CODE: &str = "sgnl://linkdevice?uuid=device-address&pub_key=BQ%2Bsecret";
const NUMBER: &str = "+14155550123";
const ACCOUNT: &str = "a1a1a1a1-a1a1-a1a1-a1a1-a1a1a1a1a1a1";

/// The daemon is the test's own user.
struct Trusting(u32);

impl HostSystem for Trusting {
    fn disk_encryption(&self) -> DiskEncryption {
        DiskEncryption::Unknown
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        Caller::User(self.0)
    }

    fn account(&self, _user_id: u32) -> Account {
        Account::Unknown
    }

    fn open_protected_file(&self, _path: &Path) -> Result<fs::File, ProtectionFault> {
        Err(ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        true
    }
}

struct Base(PathBuf);

impl Base {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc-l{}-{number}", std::process::id()));
        fs::create_dir_all(path.join("run")).expect("folders");
        Self(path)
    }

    fn socket(&self) -> PathBuf {
        self.0.join("run/control.sock")
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

/// A daemon stand-in. It sends each group of answers after one line from the client, and reports
/// the lines it was sent.
fn daemon(socket: &Path, script: Vec<Vec<Answer>>) -> JoinHandle<Vec<String>> {
    let listener = UnixListener::bind(socket).expect("bound");
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accepted");
        let mut lines = BufReader::new(stream.try_clone().expect("cloned")).lines();
        let mut received = Vec::new();
        for answers in script {
            let Some(Ok(line)) = lines.next() else {
                return received;
            };
            received.push(line);
            send(&mut stream, &answers);
        }
        // Says that nothing more will come, and goes on reading what the client sends.
        let _left = stream.shutdown(Shutdown::Write);
        received.extend(lines.map_while(Result::ok));
        received
    })
}

fn send(stream: &mut UnixStream, answers: &[Answer]) {
    for answer in answers {
        // The client may have left.
        let _left = stream.write_all(&to_line(answer));
    }
}

struct FakeTerminal {
    is_interactive: bool,
    written: String,
    typed: VecDeque<&'static str>,
}

impl FakeTerminal {
    fn typing(typed: &[&'static str]) -> Self {
        Self {
            is_interactive: true,
            written: String::new(),
            typed: typed.iter().copied().collect(),
        }
    }
}

impl Terminal for FakeTerminal {
    fn is_interactive(&self) -> bool {
        self.is_interactive
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.written.push_str(text);
        Ok(())
    }

    fn read_line(&mut self) -> Option<String> {
        self.typed.pop_front().map(|line| format!("{line}\n"))
    }
}

fn run(terminal: &mut FakeTerminal, script: Vec<Vec<Answer>>) -> (Run, Vec<String>) {
    let base = Base::new();
    let daemon = daemon(&base.socket(), script);
    let user = std::os::unix::fs::MetadataExt::uid(
        &fs::symlink_metadata(base.socket()).expect("the socket"),
    );
    let mut client =
        ControlClient::connect(&base.socket(), user, &Trusting(user)).expect("connected");
    let outcome = link::run(&mut client, terminal);
    drop(client);
    (outcome, daemon.join().expect("served"))
}

type Run = Result<Outcome, ClientError>;

fn shown(details: LinkDetails) -> Answer {
    Answer::Show {
        details: details.into_value(),
    }
}

fn asked(token: &str, details: LinkDetails) -> Answer {
    Answer::Confirm {
        token: token.to_owned(),
        details: details.into_value(),
    }
}

fn code() -> Answer {
    shown(LinkDetails::Scan {
        code: CODE.to_owned(),
        seconds_left: 255,
    })
}

fn account(retirement: Option<Retirement>) -> Answer {
    asked(
        "second",
        LinkDetails::Account {
            phone_number: NUMBER.to_owned(),
            account_id: ACCOUNT.to_owned(),
            retirement,
        },
    )
}

fn linked() -> Answer {
    let result = LinkResult {
        phone_number: NUMBER.to_owned(),
        account_id: ACCOUNT.to_owned(),
    };
    Answer::Ok {
        result: result.into_value(),
    }
}

fn refused(reason: &str) -> Answer {
    Answer::Refused {
        reason: reason.to_owned(),
        next_step: "Run `sudo sig-comm link` again.".to_owned(),
    }
}

const fn counts() -> Retirement {
    Retirement {
        approvals: 2,
        waiting_events: 1,
        unfinished_sends: 3,
    }
}

fn confirmation(token: &str, accepted: bool) -> String {
    format!(r#"{{"token":"{token}","accepted":{accepted}}}"#)
}

fn text_of(outcome: Run) -> String {
    match outcome {
        Ok(Outcome::Completed(text) | Outcome::Refused(text)) => text,
        other => panic!("no words: {other:?}"),
    }
}

/// The lines of a terminal drawing of a QR code.
fn drawn_lines(written: &str) -> Vec<&str> {
    written
        .lines()
        .filter(|line| line.contains(['\u{2580}', '\u{2584}', '\u{2588}']))
        .collect()
}

#[test]
fn draws_the_code_and_never_prints_it_as_text() {
    let mut terminal = FakeTerminal::typing(&["yes"]);
    let script = vec![
        vec![code(), account(None)],
        vec![shown(LinkDetails::Registering), linked()],
    ];
    let (outcome, received) = run(&mut terminal, script);

    assert_eq!(
        received,
        [
            r#"{"command":"link"}"#.to_owned(),
            confirmation("second", true)
        ]
    );
    let drawn = drawn_lines(&terminal.written);
    assert!(drawn.len() > 15, "{}", terminal.written);
    // Drawn in black on white, so that it reads the same on a dark and a light terminal.
    assert!(drawn.iter().all(|line| line.starts_with("\u{1b}[30;107m")));
    assert!(!terminal.written.contains("sgnl"), "{}", terminal.written);
    assert!(!terminal.written.contains("secret"));
    for expected in [
        "Linked devices",
        "45 seconds",
        "4 min 15 s",
        "Ctrl-C",
        NUMBER,
        ACCOUNT,
        "no longer cancels",
        "Adding this device",
    ] {
        assert!(terminal.written.contains(expected), "lacks {expected}");
    }
    assert!(matches!(outcome, Ok(Outcome::Completed(_))), "{outcome:?}");
    let text = text_of(outcome);
    for expected in [NUMBER, ACCOUNT, "sig-comm pending"] {
        assert!(text.contains(expected), "{text} lacks {expected}");
    }
}

#[test]
fn keeps_a_code_of_the_length_signal_issues_within_a_small_window() {
    let issued = "sgnl://linkdevice?uuid=4c2a5b3e-7f1d-4c9a-9b0e-2d6f8a1c3e5f&pub_key=\
                  BQ%2BjS0mZ9cD1x%2F7hVn4tQwEr8yUiOpAsDfGhJkLzXcV%2Fb";
    let mut terminal = FakeTerminal::typing(&[]);
    let scan = shown(LinkDetails::Scan {
        code: issued.to_owned(),
        seconds_left: 300,
    });
    let (_outcome, _received) = run(&mut terminal, vec![vec![scan]]);

    let drawn: Vec<&str> = terminal
        .written
        .lines()
        .filter(|line| line.starts_with("\u{1b}[30;107m"))
        .collect();
    let columns = |line: &str| {
        line.trim_start_matches("\u{1b}[30;107m")
            .trim_end_matches("\u{1b}[0m")
            .chars()
            .count()
    };
    assert!((20..=25).contains(&drawn.len()), "{} lines", drawn.len());
    assert!(drawn.iter().all(|line| columns(line) <= 49), "too wide");
}

#[test]
fn links_only_when_yes_is_typed() {
    for typed in [&["no"][..], &["y"], &["YES please"], &[""], &[]] {
        let mut terminal = FakeTerminal::typing(typed);
        let script = vec![
            vec![code(), account(None)],
            vec![refused("The change was declined.")],
        ];
        let (outcome, received) = run(&mut terminal, script);
        assert_eq!(received[1], confirmation("second", false), "{typed:?}");
        assert!(matches!(outcome, Ok(Outcome::Refused(_))), "{outcome:?}");
    }
}

#[test]
fn shows_what_relinking_retires_and_asks_before_any_code() {
    let mut terminal = FakeTerminal::typing(&["yes", "yes"]);
    let script = vec![
        vec![asked("first", LinkDetails::Retirement(counts()))],
        vec![code(), account(Some(counts()))],
        vec![shown(LinkDetails::Registering), linked()],
    ];
    let (outcome, received) = run(&mut terminal, script);
    assert!(matches!(outcome, Ok(Outcome::Completed(_))), "{outcome:?}");
    assert_eq!(received[1], confirmation("first", true));
    assert_eq!(received[2], confirmation("second", true));

    let question = terminal
        .written
        .split("\u{1b}[30;107m")
        .next()
        .expect("what came before the code");
    for expected in [
        "approved contacts and groups: 2",
        "waiting events: 1",
        "unfinished sends: 3",
        "cannot be undone",
    ] {
        assert!(question.contains(expected), "{question} lacks {expected}");
    }
    let after_the_code = terminal
        .written
        .rsplit("\u{1b}[0m")
        .next()
        .expect("the rest");
    assert!(
        after_the_code.contains("approved contacts and groups: 2"),
        "{after_the_code}"
    );
}

#[test]
fn repeats_why_the_daemon_refused_and_escapes_it() {
    for reason in [
        "Another linking attempt is in progress.",
        "The linking attempt expired.",
        "What relinking would retire has changed.",
        "bad \u{1b}[31m value",
    ] {
        let mut terminal = FakeTerminal::typing(&[]);
        let (outcome, _received) = run(&mut terminal, vec![vec![refused(reason)]]);
        let text = text_of(outcome);
        assert!(text.starts_with("Refused: "), "{text}");
        assert!(!text.contains('\u{1b}'), "{text}");
        assert!(text.contains("sig-comm link"), "{text}");
    }
}

#[test]
fn escapes_what_the_daemon_says_about_the_account() {
    let mut terminal = FakeTerminal::typing(&["no"]);
    let question = asked(
        "second",
        LinkDetails::Account {
            phone_number: "+1\u{1b}[2J".to_owned(),
            account_id: "id\u{202e}".to_owned(),
            retirement: None,
        },
    );
    let script = vec![vec![question], vec![refused("declined")]];
    let (_outcome, _received) = run(&mut terminal, script);
    assert!(
        !terminal.written.contains('\u{202e}'),
        "{}",
        terminal.written
    );
    assert!(
        !terminal.written.contains("+1\u{1b}"),
        "{}",
        terminal.written
    );
}

#[test]
fn ends_without_an_answer_when_the_daemon_leaves_or_says_something_else() {
    for script in [
        vec![vec![code()]],
        vec![vec![shown(LinkDetails::Registering)]],
        vec![vec![Answer::Show {
            details: Details::from("no stage"),
        }]],
        vec![vec![Answer::done()]],
    ] {
        let mut terminal = FakeTerminal::typing(&[]);
        let (outcome, _received) = run(&mut terminal, script);
        assert!(
            matches!(
                outcome,
                Ok(Outcome::NoUsableAnswer) | Err(ClientError::BadAnswer)
            ),
            "{outcome:?}"
        );
    }
}

#[test]
fn sends_nothing_unless_both_ends_are_a_terminal() {
    let mut terminal = FakeTerminal::typing(&["yes"]);
    terminal.is_interactive = false;
    let (outcome, received) = run(&mut terminal, vec![vec![code()]]);
    assert_eq!(received, Vec::<String>::new());
    assert_eq!(terminal.written, "");
    assert!(text_of(outcome).contains("terminal"));
}

#[test]
fn refuses_to_show_the_code_to_a_file_or_pipe() {
    let base = Base::new();
    let daemon = daemon(&base.socket(), vec![vec![code()]]);
    let output = Command::new(env!("CARGO_BIN_EXE_sig-comm"))
        .arg("--base-folder")
        .arg(&base.0)
        .arg("link")
        .output()
        .expect("the program runs");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stdout, b"");
    let refusal = String::from_utf8(output.stderr).expect("text");
    assert!(refusal.contains("terminal"), "{refusal}");
    assert_eq!(daemon.join().expect("served"), Vec::<String>::new());
}
