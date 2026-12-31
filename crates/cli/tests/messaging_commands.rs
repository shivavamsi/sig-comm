//! The four messaging commands as a person or a script meets them.

mod support;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Output, Stdio};

use sig_comm_contract::notification::Outcome;
use sig_comm_contract::rejection::Rejection;
use support::{Behaviour, Daemon, delivery, message};

const PROGRAM: &str = env!("CARGO_BIN_EXE_sig-comm");
const SIGINT: i32 = 2;

fn command(daemon: &Daemon, arguments: &[&str]) -> Command {
    let mut command = Command::new(PROGRAM);
    command
        .arg("--base-folder")
        .arg(daemon.path())
        .args(arguments)
        .env("TZ", "UTC")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn typed(daemon: &Daemon, arguments: &[&str], input: &[u8]) -> Output {
    let mut running = command(daemon, arguments)
        .spawn()
        .expect("the program runs");
    let mut stdin = running.stdin.take().expect("piped");
    // The program may refuse before it has read everything.
    let _closed_already = stdin.write_all(input);
    drop(stdin);
    running.wait_with_output().expect("it ends")
}

fn run(daemon: &Daemon, arguments: &[&str]) -> Output {
    typed(daemon, arguments, b"")
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}

fn exit(output: &Output) -> i32 {
    output.status.code().expect("it exits")
}

/// What a chat printed, with `WHEN` in place of the time each accepted line was taken.
fn without_send_times(output: &[u8]) -> String {
    let line_of = |line: &str| {
        let Some((start, typed)) = line.split_once(" me: ") else {
            return format!("{line}\n");
        };
        let (chat, when) = start.split_once(' ').expect("a time");
        let shape: String = when
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00 00:00:00", "{line}");
        format!("{chat} WHEN me: {typed}\n")
    };
    text(output).lines().map(line_of).collect()
}

#[test]
fn inbox_prints_what_waits_once_and_ends() {
    let daemon = Daemon::with_waiting(vec![
        message("e-1", "alex", "Is the build done?"),
        delivery("e-2", "s-91c2", Outcome::Sent, None),
    ]);

    let first = run(&daemon, &["inbox"]);
    let second = run(&daemon, &["inbox"]);

    assert_eq!(exit(&first), 0, "{}", text(&first.stderr));
    assert_eq!(
        text(&first.stdout),
        "[alex] 2026-12-21 09:14:02 alex: Is the build done?\nsent s-91c2 (1 of 1 parts)\n"
    );
    assert_eq!(exit(&second), 0, "{}", text(&second.stderr));
    assert_eq!(text(&second.stdout), "");
}

#[test]
fn send_prints_queued_with_the_send_id_and_leaves_what_waits() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "waits")]);

    let given = run(&daemon, &["send", "alex", "Hello"]);
    let read = typed(&daemon, &["send", "alex"], b"Two\nlines\n");

    assert_eq!(exit(&given), 0, "{}", text(&given.stderr));
    assert_eq!(text(&given.stdout), "queued s-1\n");
    assert_eq!(text(&read.stdout), "queued s-2\n");
    let behaviour = daemon.behaviour();
    let sent: Vec<(&str, &str)> = behaviour
        .sends
        .iter()
        .map(|send| (send.text.as_str(), send.scope_id.as_str()))
        .collect();
    assert_eq!(sent, [("Hello", "scope-1"), ("Two\nlines", "scope-1")]);
    assert_eq!(behaviour.sends[0].chat.to_string(), "alex");
    assert_ne!(behaviour.sends[0].client_id, behaviour.sends[1].client_id);
    assert_eq!(behaviour.acknowledged.len(), 0);
}

#[test]
fn send_refuses_nothing_and_too_much_without_sending() {
    let daemon = Daemon::start(Behaviour::default());

    for input in [&b""[..], b"\n", &[b'a'; 10_241], &[0xff, 0xfe]] {
        let output = typed(&daemon, &["send", "alex"], input);

        assert_eq!(exit(&output), 1, "{}", input.len());
        assert_eq!(text(&output.stdout), "");
        assert_ne!(text(&output.stderr), "");
    }
    assert_eq!(daemon.behaviour().sends.len(), 0);
}

#[test]
fn says_why_it_was_refused_and_exits_with_one() {
    let cases = [
        (
            Rejection::AlreadyConnected,
            None,
            "Another messaging command",
        ),
        (Rejection::WrongApp, None, "account"),
        (
            Rejection::DeniedChat,
            Some(()),
            "not a chat of the terminal",
        ),
        (Rejection::Capacity, Some(()), "sig-comm inbox"),
    ];

    for (refusal, at_send, said) in cases {
        let daemon = Daemon::start(Behaviour {
            refuses_hello: at_send.is_none().then_some(refusal),
            refuses_send: at_send.map(|()| refusal),
            ..Behaviour::default()
        });

        let output = run(&daemon, &["send", "alex", "Hello"]);

        assert_eq!(exit(&output), 1, "{refusal:?}");
        let why = text(&output.stderr);
        assert!(why.contains(said), "{refusal:?}: {why}");
    }
}

#[test]
fn chat_sends_each_line_to_its_chat_until_quit() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "/quit")]);

    let output = typed(&daemon, &["chat", "alex"], b"one\n\ntwo\n/quit\nthree\n");

    assert_eq!(exit(&output), 0, "{}", text(&output.stderr));
    // The text that says /quit is only shown.
    assert_eq!(
        without_send_times(&output.stdout),
        "[alex] 2026-12-21 09:14:02 alex: /quit\n\
         [alex] WHEN me: one\nqueued s-1\n\
         [alex] WHEN me: two\nqueued s-2\n"
    );
    let behaviour = daemon.behaviour();
    let sent: Vec<String> = behaviour
        .sends
        .iter()
        .map(|send| format!("{} {}", send.chat, send.text))
        .collect();
    assert_eq!(sent, ["alex one", "alex two"]);
    assert_eq!(behaviour.hello_chats, [Some("alex".to_owned())]);
    assert_eq!(behaviour.acknowledged, ["e-1"]);
}

#[test]
fn chat_skips_a_line_too_long_to_send_and_ends_with_a_failure() {
    let daemon = Daemon::start(Behaviour::default());
    let input = [vec![b'a'; 20_000], b"\nshort\n".to_vec()].concat();

    let output = typed(&daemon, &["chat", "alex"], &input);

    assert_eq!(exit(&output), 1);
    assert!(text(&output.stderr).contains("too long"));
    let behaviour = daemon.behaviour();
    let sent: Vec<&str> = behaviour
        .sends
        .iter()
        .map(|send| send.text.as_str())
        .collect();
    assert_eq!(sent, ["short"]);
}

#[test]
fn chat_ends_with_a_failure_when_the_daemon_closes_the_connection() {
    let daemon = Daemon::start(Behaviour {
        closes_after_replay: true,
        ..Behaviour::default()
    });
    let mut running = command(&daemon, &["chat", "alex"])
        .spawn()
        .expect("the program runs");
    // Kept open, so that the input does not end.
    let _stdin = running.stdin.take();

    let output = running.wait_with_output().expect("it ends");

    assert_eq!(exit(&output), 1);
    assert!(text(&output.stderr).contains("closed the connection"));
}

#[test]
fn listen_and_chat_go_on_after_the_replay_until_interrupted() {
    for arguments in [&["listen"][..], &["chat", "alex"]] {
        let daemon = Daemon::start(Behaviour {
            later: vec![message("e-2", "alex", "live")],
            waiting: vec![message("e-1", "alex", "waited")],
            ..Behaviour::default()
        });
        // A test run in the background may have interrupts ignored, which the program would
        // inherit.
        let mut running = Command::new("perl")
            .args(["-e", "$SIG{INT}='DEFAULT'; exec @ARGV or die"])
            .args([PROGRAM, "--base-folder"])
            .arg(daemon.path())
            .args(arguments)
            .env("TZ", "UTC")
            // Held open, so that a chat does not end with its input.
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the program runs");
        let mut lines = BufReader::new(running.stdout.take().expect("piped")).lines();
        let mut next = || lines.next().expect("a line").expect("text");
        assert!(next().ends_with("alex: waited"), "{arguments:?}");
        assert!(next().ends_with("alex: live"), "{arguments:?}");
        while daemon.behaviour().acknowledged.len() < 2 {
            std::thread::yield_now();
        }

        let interrupted = Command::new("kill")
            .args(["-INT", &running.id().to_string()])
            .status()
            .expect("kill runs");

        assert!(interrupted.success());
        assert_eq!(running.wait().expect("it ends").signal(), Some(SIGINT));
    }
}

#[test]
fn exits_with_three_without_a_daemon_and_two_for_a_wrong_command() {
    let daemon = Daemon::start(Behaviour::default());
    std::fs::remove_file(daemon.socket()).expect("removed");

    let absent = run(&daemon, &["inbox"]);

    assert_eq!(exit(&absent), 3, "{}", text(&absent.stderr));
    for arguments in [&["send"][..], &["chat"], &["inbox", "alex"]] {
        assert_eq!(exit(&run(&daemon, arguments)), 2, "{arguments:?}");
    }
}

#[test]
fn leaves_no_file_behind() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "private words")]);
    let home = daemon.path().join("home");
    std::fs::create_dir(&home).expect("a home");

    for (arguments, input) in [
        (&["chat", "alex"][..], &b"my reply\n"[..]),
        (&["inbox"], b""),
        (&["send", "alex"], b"more"),
    ] {
        let mut running = command(&daemon, arguments)
            .current_dir(&home)
            .env("HOME", &home)
            .env("TMPDIR", &home)
            .spawn()
            .expect("the program runs");
        let mut stdin = running.stdin.take().expect("piped");
        stdin.write_all(input).expect("typed");
        drop(stdin);
        assert!(running.wait().expect("it ends").success(), "{arguments:?}");
    }

    let left: Vec<_> = std::fs::read_dir(&home).expect("read").collect();
    assert_eq!(left.len(), 0, "{left:?}");
}

#[test]
fn chat_shows_control_characters_of_a_typed_line_as_text() {
    let daemon = Daemon::start(Behaviour::default());

    let output = typed(&daemon, &["chat", "alex"], b"a\x1b[2Jb\r\n/quit\n");

    assert_eq!(
        without_send_times(&output.stdout),
        "[alex] WHEN me: a\\u{1b}[2Jb\\u{d}\nqueued s-1\n"
    );
}

#[test]
fn chat_goes_on_past_a_refused_line_and_ends_with_a_failure() {
    let daemon = Daemon::start(Behaviour {
        refuses_send: Some(Rejection::TimerActive),
        ..Behaviour::default()
    });

    let output = typed(&daemon, &["chat", "alex"], b"one\ntwo\n/quit\n");

    assert_eq!(exit(&output), 1);
    assert_eq!(text(&output.stdout), "");
    let why = text(&output.stderr);
    assert!(why.contains("Not sent: timer_active"), "{why}");
    assert!(why.contains("not every line"), "{why}");
    assert_eq!(daemon.behaviour().sends.len(), 2);
}
