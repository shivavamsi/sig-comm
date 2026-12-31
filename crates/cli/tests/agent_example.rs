//! The example client in `examples/agent.rs`, which meets the daemon as the app `agent`.

mod support;

use std::path::Path;
use std::process::{Command, Output};

use sig_comm_contract::notification::Notification;
use support::{Behaviour, Daemon, message};

fn run(daemon: &Daemon, arguments: &[&str]) -> Output {
    // Cargo builds examples beside the programs, but names no variable for them.
    let examples = Path::new(env!("CARGO_BIN_EXE_sig-comm")).with_file_name("examples");
    Command::new(examples.join("agent"))
        .arg("--base-folder")
        .arg(daemon.path())
        .args(arguments)
        .env("TZ", "UTC")
        .output()
        .expect("the example runs")
}

/// What the example printed. It has to end well.
fn agent(daemon: &Daemon, arguments: &[&str]) -> String {
    let output = run(daemon, arguments);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("text")
}

#[test]
fn prints_what_waits_for_one_chat_takes_it_over_and_ends() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "Is the build done?")]);

    let printed = agent(&daemon, &["alex"]);

    assert_eq!(
        printed,
        "[alex] 2026-12-21 09:14:02 alex: Is the build done?\nInbox complete.\n"
    );
    let behaviour = daemon.behaviour();
    assert_eq!(behaviour.hello_apps, ["agent"]);
    assert_eq!(behaviour.hello_chats, [Some("alex".to_owned())]);
    assert_eq!(behaviour.acknowledged, ["e-1"]);
}

#[test]
fn prints_and_takes_over_the_owners_text_without_answering_it() {
    let mut own = message("e-1", "alex", "on my way");
    if let Notification::Message(notice) = &mut own {
        notice.sender_alias = None;
        notice.is_own = true;
    }
    let daemon = Daemon::with_waiting(vec![own, message("e-2", "alex", "see you")]);

    let printed = agent(&daemon, &["alex"]);

    assert_eq!(
        printed,
        "[alex] 2026-12-21 09:14:02 me: on my way\n[alex] 2026-12-21 09:14:02 alex: see you\nInbox complete.\n"
    );
    let behaviour = daemon.behaviour();
    assert_eq!(behaviour.sends.len(), 0);
    assert_eq!(behaviour.acknowledged, ["e-1", "e-2"]);
}

#[test]
fn queues_one_text_and_leaves_what_waits() {
    let daemon = Daemon::with_waiting(vec![message("e-1", "alex", "waits")]);

    let printed = agent(&daemon, &["alex", "Yes, it passed."]);

    assert_eq!(printed, "queued s-1\n");
    let behaviour = daemon.behaviour();
    assert_eq!(behaviour.sends.len(), 1);
    assert_eq!(behaviour.sends[0].text, "Yes, it passed.");
    assert_eq!(behaviour.acknowledged.len(), 0);
}

#[test]
fn listens_once_the_replay_ends_and_says_when_the_connection_is_lost() {
    let daemon = Daemon::start(Behaviour {
        closes_after_replay: true,
        ..Behaviour::default()
    });

    let output = run(&daemon, &["--listen", "alex"]);

    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Listening for alex. Press Ctrl-C to stop.\n"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("closed the connection"));
}
