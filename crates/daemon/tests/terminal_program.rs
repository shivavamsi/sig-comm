//! The `sig-comm` program as the app `terminal`, against a real daemon and a simulated Signal.
//! No crate may depend on a program, so the built one beside `sig-commd` is run.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::control::Request;
use sig_comm_core::host::Caller;
use support::apps::{AGENT, Receiving, TERMINAL, TWO_APPS, wait_until};
use support::{asks, set};

const DEADLINE: Duration = Duration::from_secs(10);

/// The program run as the account with this user ID, which the daemon is told of.
fn program(receiving: &Receiving, user_id: u32, arguments: &[&str]) -> Command {
    let program = Path::new(env!("CARGO_BIN_EXE_sig-commd")).with_file_name("sig-comm");
    assert!(
        program.exists(),
        "build it first: cargo build -p sig-comm-cli"
    );
    set(&receiving.host.caller, Caller::User(user_id));
    let run_folder = receiving.base.layout().run_folder();
    let mut command = Command::new(program);
    command
        .arg("--base-folder")
        .arg(run_folder.parent().expect("within the base folder"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run(receiving: &Receiving, arguments: &[&str]) -> Output {
    let running = program(receiving, TERMINAL, arguments)
        .spawn()
        .expect("the program runs");
    running.wait_with_output().expect("it ends")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("text")
}

/// The command succeeded and printed this.
fn printed(output: &Output) -> String {
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    text(&output.stdout)
}

/// A command left running, whose lines are waited for no longer than the deadline.
struct Running {
    child: Child,
    input: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Running {
    fn start(receiving: &Receiving, arguments: &[&str]) -> Self {
        let mut child = program(receiving, TERMINAL, arguments)
            .spawn()
            .expect("the program runs");
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().expect("piped"));
        let (sender, lines) = channel();
        thread::spawn(move || {
            output
                .lines()
                .map_while(Result::ok)
                .try_for_each(|line| sender.send(line))
        });
        Self {
            child,
            input,
            lines,
        }
    }

    fn line(&self) -> String {
        self.lines.recv_timeout(DEADLINE).expect("a line")
    }

    fn types(&mut self, line: &str) {
        let input = self.input.as_mut().expect("open");
        writeln!(input, "{line}").expect("typed");
    }

    fn ends(mut self) -> Output {
        wait_until("the command to end", || {
            self.child.try_wait().expect("waited").is_some()
        });
        self.child.wait_with_output().expect("ended")
    }
}

fn sam_read(receiving: &Receiving) -> Vec<String> {
    let read = receiving.sam.reads();
    read.into_iter().map(|read| read.text).collect()
}

#[test]
fn reads_what_waits_sends_and_later_shows_the_result() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.sam_writes("Is the build done?");

    let first = printed(&run(&receiving, &["inbox"]));
    let began = Instant::now();
    let again = printed(&run(&receiving, &["inbox"]));
    let took = began.elapsed();
    let queued = printed(&run(&receiving, &["send", "sam", "Yes"]));

    assert!(first.starts_with("[sam] 20"), "{first}");
    assert!(first.ends_with(" sam: Is the build done?\n"), "{first}");
    assert_eq!(again, "");
    writeln!(std::io::stdout(), "empty inbox took {took:?}").expect("noted");
    assert!(took < Duration::from_secs(2), "{took:?}");
    let send_id = queued.strip_prefix("queued ").expect("queued").trim_end();
    wait_until("the text to go out", || sam_read(&receiving) == ["Yes"]);
    // A result is kept until it is taken over, also across a restart.
    receiving.restart();
    let mut results = String::new();
    wait_until("the result", || {
        results = printed(&run(&receiving, &["inbox"]));
        !results.is_empty()
    });
    assert_eq!(results, format!("sent {send_id} (1 of 1 parts)\n"));
}

#[test]
fn holds_a_conversation_in_both_directions() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.sam_writes("hi");
    let mut chat = Running::start(&receiving, &["chat", "sam"]);
    assert!(chat.line().ends_with(" sam: hi"));

    chat.types("hello sam");

    let queued = chat.line();
    let send_id = queued.strip_prefix("queued ").expect("queued");
    assert_eq!(chat.line(), format!("sent {send_id} (1 of 1 parts)"));
    assert_eq!(sam_read(&receiving), ["hello sam"]);
    receiving.sam_writes("bye");
    assert!(chat.line().ends_with(" sam: bye"));
    chat.types("/quit");
    printed(&chat.ends());
}

#[test]
fn refuses_a_second_command_while_one_listens_and_the_listener_goes_on() {
    let mut receiving = Receiving::start(TWO_APPS);
    let mut listening = Running::start(&receiving, &["listen"]);
    receiving.sam_writes("one");
    assert!(listening.line().ends_with(" sam: one"));

    let second = run(&receiving, &["inbox"]);

    assert_eq!(second.status.code(), Some(1));
    assert!(text(&second.stderr).contains("Another messaging command"));
    receiving.sam_writes("two");
    assert!(listening.line().ends_with(" sam: two"));
    listening.child.kill().expect("stopped");
}

#[test]
fn keeps_what_could_not_be_written() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.sam_writes("kept");
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);

    let closed = program(&receiving, TERMINAL, &["inbox"])
        .stdout(writer)
        .spawn()
        .expect("the program runs")
        .wait_with_output()
        .expect("it ends");

    assert_eq!(closed.status.code(), Some(1));
    assert!(text(&closed.stderr).contains("could not be written"));
    let mut shown = String::new();
    wait_until("the connection to be free", || {
        shown = text(&run(&receiving, &["inbox"]).stdout);
        !shown.is_empty()
    });
    assert!(shown.ends_with(" sam: kept\n"), "{shown}");
}

#[test]
fn ends_a_chat_that_the_administrator_takes_away() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.sam_writes("hi");
    let chat = Running::start(&receiving, &["chat", "sam"]);
    assert!(chat.line().ends_with(" sam: hi"));

    let alias = "sam".to_owned();
    let (_client, _answer) = asks(
        &receiving.base,
        &receiving.host,
        &Request::Untrust { alias },
    );

    let ended = chat.ends();
    assert_eq!(ended.status.code(), Some(1));
    assert!(text(&ended.stderr).contains("closed the connection"));
    let refused = run(&receiving, &["send", "sam", "still there?"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(text(&refused.stderr).contains("not a chat of the terminal"));
}

#[test]
fn is_refused_under_the_account_of_another_app() {
    let receiving = Receiving::start(TWO_APPS);

    let other = program(&receiving, AGENT, &["inbox"])
        .spawn()
        .expect("the program runs")
        .wait_with_output()
        .expect("it ends");

    assert_eq!(other.status.code(), Some(1));
    assert!(text(&other.stderr).contains("account"));
}

#[test]
fn neither_shows_nor_sends_to_another_apps_chat() {
    let mut receiving = Receiving::start(TWO_APPS);
    // This chat is the agent's, which is not connected.
    receiving.alex_writes("for the agent");
    receiving.sam_writes("for the terminal");

    let shown = printed(&run(&receiving, &["inbox"]));
    let sent = run(&receiving, &["send", "alex", "hello"]);
    let chat = program(&receiving, TERMINAL, &["chat", "alex"])
        .spawn()
        .expect("the program runs")
        .wait_with_output()
        .expect("it ends");

    assert!(shown.ends_with(" sam: for the terminal\n"), "{shown}");
    assert!(!shown.contains("agent"), "{shown}");
    for refused in [sent, chat] {
        assert_eq!(refused.status.code(), Some(1));
        let why = text(&refused.stderr);
        assert!(why.contains("not a chat of the terminal"), "{why}");
    }
    let mut agent = receiving.connect(AGENT);
    agent.introduce("agent");
    assert_eq!(agent.message().text, "for the agent");
}
