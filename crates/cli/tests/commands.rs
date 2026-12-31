use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

/// A base folder with a daemon stand-in that answers one request.
struct Base(PathBuf);

impl Base {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc-i{}-{number}", std::process::id()));
        fs::create_dir_all(path.join("run")).expect("folders");
        Self(path)
    }

    fn answering(answer: &str) -> Self {
        let base = Self::new();
        let listener = UnixListener::bind(base.0.join("run/control.sock")).expect("bound");
        let answer = answer.to_owned();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accepted");
            let mut request = String::new();
            BufReader::new(&stream)
                .read_line(&mut request)
                .expect("read");
            writeln!(stream, "{answer}").expect("answered");
        });
        base
    }

    /// A stand-in for the status socket: one answer to whoever connects, then it closes.
    fn telling(answer: &str) -> Self {
        let base = Self::new();
        let listener = UnixListener::bind(base.0.join("run/status.sock")).expect("bound");
        let answer = answer.to_owned();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accepted");
            writeln!(stream, "{answer}").expect("answered");
        });
        base
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sig-comm"))
            .arg("--base-folder")
            .arg(&self.0)
            .args(arguments)
            .output()
            .expect("the program runs")
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("text")
}

#[test]
fn shows_why_the_daemon_cannot_work_and_what_to_do() {
    let base = Base::telling(concat!(
        r#"{"answer":"ok","result":{"ready":false,"blocked":[{"reason":"Not linked.","#,
        r#""next_step":"Link it."}],"warnings":["Disk encryption is off."]}}"#
    ));
    let output = base.run(&["status"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        "sig-comm is not ready to send or receive messages.\n- Not linked.\n  Next: Link it.\n\
         Warning: Disk encryption is off.\n"
    );
}

#[test]
fn sets_the_next_step_apart_from_the_details() {
    let base = Base::telling(concat!(
        r#"{"answer":"ok","result":{"ready":false,"blocked":[{"reason":"Not linked.","#,
        r#""next_step":"Link it."}],"warnings":[],"facts":{"connection":"blocked","#,
        r#""connection_since_ms":null,"daemon_version":"0.1.0","libsignal_version":"0.9","#,
        r#""libsignal_released_ms":1796083200000,"started_ms":null,"previous_exit":"none","#,
        r#""restarts_in_last_day":0,"own":[],"totals":null}}}"#
    ));
    let output = base.run(&["status"]);
    assert!(
        text(&output.stdout).starts_with(
            "sig-comm is not ready to send or receive messages.\n- Not linked.\n  Next: Link it.\n\
             \nConnection: not connected\n"
        ),
        "{output:?}"
    );
}

#[test]
fn says_when_the_daemon_is_ready_and_when_settings_were_reloaded() {
    let ready =
        Base::telling(r#"{"answer":"ok","result":{"ready":true,"blocked":[],"warnings":[]}}"#);
    assert_eq!(text(&ready.run(&["status"]).stdout), "sig-comm is ready.\n");
    let reloaded = Base::answering(r#"{"answer":"ok","result":null}"#);
    let output = reloaded.run(&["reload"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(text(&output.stdout), "Settings reloaded.\n");
}

#[test]
fn exits_with_one_and_the_reason_when_refused_and_escapes_control_characters() {
    let base = Base::answering(
        r#"{"answer":"refused","reason":"bad \u001b[31m value","next_step":"Fix it."}"#,
    );
    let output = base.run(&["reload"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "Refused: bad \\u{1b}[31m value\nNext: Fix it.\n"
    );
}

#[test]
fn exits_with_three_when_the_daemon_cannot_be_reached_or_verified() {
    let absent = Base::new();
    for base in [&absent, &Base::telling("not an answer")] {
        let output = base.run(&["status"]);
        assert_eq!(output.status.code(), Some(3), "{}", text(&output.stderr));
        assert_ne!(output.stderr, b"");
    }
    fs::write(absent.0.join("run/status.sock"), "").expect("a plain file");
    assert_eq!(absent.run(&["status"]).status.code(), Some(3));
}

/// The daemon says nothing to anyone but root, so these tests run as an ordinary user would.
#[test]
fn points_an_ordinary_user_to_sudo_when_the_daemon_closes_without_answering() {
    let base = Base::new();
    let listener = UnixListener::bind(base.0.join("run/status.sock")).expect("bound");
    thread::spawn(move || drop(listener.accept()));
    let output = base.run(&["status"]);
    assert_eq!(output.status.code(), Some(3));
    assert!(
        text(&output.stderr).contains("sudo"),
        "{}",
        text(&output.stderr)
    );
}

#[test]
fn exits_with_two_for_a_wrong_command() {
    let base = Base::new();
    for arguments in [&[][..], &["restart"], &["status", "--verbose"]] {
        assert_eq!(base.run(arguments).status.code(), Some(2), "{arguments:?}");
    }
}

#[test]
fn offers_the_two_lists_and_refuses_the_old_command() {
    let base = Base::new();
    let help = base.run(&["--help"]);
    let help = text(&help.stdout);
    assert!(
        help.contains("\n  list-contacts ") && help.contains("\n  list-groups "),
        "{help}"
    );
    assert!(!help.contains("\n  list "), "{help}");
    let output = base.run(&["list"]);
    assert_eq!(output.status.code(), Some(2));
    let refusal = text(&output.stderr);
    assert!(
        refusal.contains("unrecognized subcommand 'list'"),
        "{refusal}"
    );
}

#[test]
fn prints_each_fact_on_its_own_line_and_says_what_is_unknown() {
    let base = Base::telling(concat!(
        r#"{"answer":"ok","result":{"ready":true,"blocked":[],"warnings":["Old library."],"#,
        r#""facts":{"connection":"waiting","connection_since_ms":1798103642000,"#,
        r#""daemon_version":"0.1.0","libsignal_version":"0.9\u001b","#,
        r#""libsignal_released_ms":1796083200000,"started_ms":null,"previous_exit":"unknown","#,
        r#""restarts_in_last_day":null,"own":[],"totals":{"queue":{"waiting_events":3,"#,
        r#""waiting_bytes":1200,"unfinished_parts":2,"oldest_age_ms":12500,"#,
        r#""discarded":{"expired":2},"recovery_failures":1,"blocked_chats":0},"#,
        r#""apps":{"echo":null},"storage":{"used_bytes":10,"budget_bytes":50,"#,
        r#""reserve_bytes":5},"pending_senders":null}}}}"#
    ));
    let output = base.run(&["status"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "sig-comm is ready.
Connection: waiting
Since: 2026-12-24 09:14:02 UTC
Version: 0.1.0
Signal library: 0.9\\u{1b}
Signal library released: 2026-12-01
Started: unknown
Previous run: unknown
Restarts in the last 24 hours: unknown
Storage used: 10 bytes
Storage limit: 50 bytes
Storage reserve: 5 bytes
Pending senders: unknown
All apps:
  Waiting events: 3
  Waiting bytes: 1200
  Unfinished parts: 2
  Oldest waiting: 12 s
  Discarded (expired): 2
  Repair failures: 1
  Blocked chats: 0
App echo: unknown
Warning: Old library.
"
    );
}

#[test]
fn asks_the_control_socket_where_a_held_daemon_opens_no_status_socket() {
    let base = Base::answering(concat!(
        r#"{"answer":"ok","result":{"ready":false,"blocked":[{"reason":"An upgrade is in "#,
        r#"progress.","next_step":"Finish it."}],"warnings":[]}}"#
    ));
    let output = base.run(&["status"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(
        text(&output.stdout).contains("Next: Finish it."),
        "{output:?}"
    );
}
