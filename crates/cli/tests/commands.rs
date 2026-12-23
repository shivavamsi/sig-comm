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
    let base = Base::answering(concat!(
        r#"{"answer":"ok","result":{"ready":false,"blocked":[{"reason":"Not linked.","#,
        r#""next_step":"Link it."}],"warnings":["Disk encryption is off."]}}"#
    ));
    let output = base.run(&["status"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        text(&output.stdout),
        "sig-comm is blocked.\n- Not linked.\n  Next: Link it.\nWarning: Disk encryption is off.\n"
    );
}

#[test]
fn says_when_the_daemon_is_ready_and_when_settings_were_reloaded() {
    let ready =
        Base::answering(r#"{"answer":"ok","result":{"ready":true,"blocked":[],"warnings":[]}}"#);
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
    for base in [&absent, &Base::answering("not an answer")] {
        let output = base.run(&["status"]);
        assert_eq!(output.status.code(), Some(3), "{}", text(&output.stderr));
        assert_ne!(output.stderr, b"");
    }
    fs::write(absent.0.join("run/control.sock"), "").expect("a plain file");
    assert_eq!(absent.run(&["status"]).status.code(), Some(3));
}

/// The daemon says nothing to anyone but root, so these tests run as an ordinary user would.
#[test]
fn points_an_ordinary_user_to_sudo_when_the_daemon_closes_without_answering() {
    let base = Base::new();
    let listener = UnixListener::bind(base.0.join("run/control.sock")).expect("bound");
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
