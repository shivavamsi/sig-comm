//! The `sig-comm` program as the app `terminal`, against a real daemon and a simulated Signal.
//! No crate may depend on a program, so the built one beside `sig-commd` is run.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

#[cfg(target_os = "macos")]
use std::fs;
#[cfg(target_os = "macos")]
use std::io::Read;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use sig_comm_contract::control::Request;
use sig_comm_core::host::Caller;
use support::apps::{AGENT, Receiving, TERMINAL, TWO_APPS, status_of, wait_until};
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
    receiving.leave_for_terminal("Is the build done?");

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
    // Stopped before the server's answer is saved, the daemon can only call the send uncertain.
    wait_until("the result to be saved", || {
        status_of(&receiving.base, &receiving.host, 0)
            .and_then(|status| status.facts.totals?.queue)
            .is_some_and(|queue| queue.unfinished_parts == 0)
    });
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
    receiving.leave_for_terminal("hi");
    let mut chat = Running::start(&receiving, &["chat", "sam"]);
    assert!(chat.line().ends_with(" sam: hi"));

    chat.types("hello sam");

    let own = chat.line();
    assert!(own.starts_with("[sam] 20"), "{own}");
    assert!(own.ends_with(" me: hello sam"), "{own}");
    let queued = chat.line();
    let send_id = queued.strip_prefix("queued ").expect("queued");
    assert_eq!(chat.line(), format!("sent {send_id} (1 of 1 parts)"));
    assert_eq!(sam_read(&receiving), ["hello sam"]);
    receiving.sam_writes("bye");
    let bye = chat.line();
    // Piped, so that nothing moves a cursor.
    assert!(
        bye.starts_with("[sam]") && bye.ends_with(" sam: bye"),
        "{bye:?}"
    );
    chat.types("/quit");
    printed(&chat.ends());
}

#[test]
fn refuses_a_second_command_while_one_listens_and_the_listener_goes_on() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_terminal("one");
    let mut listening = Running::start(&receiving, &["listen"]);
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
    receiving.leave_for_terminal("kept");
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
    receiving.leave_for_terminal("hi");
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
    receiving.leave_for_agent("for the agent");
    receiving.leave_for_terminal("for the terminal");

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

/// A command in a terminal of its own, which the system's `script` makes. Its settings are printed
/// before the command, and how it ended and the settings after it. While it runs, a second part of
/// the shell tells what is set once the file `$ASKED` is there.
#[cfg(target_os = "macos")]
struct InTerminal {
    child: Child,
    keyboard: ChildStdin,
    chunks: Receiver<Vec<u8>>,
    shown: Vec<u8>,
    seen: usize,
    asked: PathBuf,
}

#[cfg(target_os = "macos")]
impl InTerminal {
    fn start(receiving: &Receiving, arguments: &[&str]) -> Self {
        let command = program(receiving, TERMINAL, arguments);
        // An interrupt ends the command and leaves the shell to report it. The terminal is asked
        // through the descriptor the shell has, as not every computer can open it again by name.
        let around = r#"exec 3<&0; trap : INT; stty -g
            { until [ -e "$ASKED" ]; do sleep 0.1; done
              stty -a <&3 >"$ASKED.told" 2>&1; echo "stty ended $?" >>"$ASKED.told"; } &
            "$0" "$@"; echo "ended $?"; stty -g; kill $! 2>/dev/null; true"#;
        let asked = receiving.base.layout().run_folder().join("asked");
        let mut child = Command::new("/usr/bin/script")
            .args(["-q", "/dev/null", "/bin/sh", "-c", around])
            .arg(command.get_program())
            .args(command.get_args())
            .env("ASKED", &asked)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("script runs");
        let keyboard = child.stdin.take().expect("piped");
        let mut screen = child.stdout.take().expect("piped");
        let (sender, chunks) = channel();
        thread::spawn(move || {
            let mut chunk = [0; 1_024];
            while let Ok(length @ 1..) = screen.read(&mut chunk) {
                if sender.send(chunk[..length].to_vec()).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            keyboard,
            chunks,
            shown: Vec::new(),
            seen: 0,
            asked,
        }
    }

    /// What was shown since the last wait, up to and including `end`.
    fn shows(&mut self, end: &str) -> String {
        loop {
            let unseen = String::from_utf8_lossy(&self.shown[self.seen..]).into_owned();
            if let Some(at) = unseen.find(end) {
                let mut upto = unseen.clone();
                upto.truncate(at + end.len());
                self.seen += upto.len();
                return upto;
            }
            match self.chunks.recv_timeout(DEADLINE) {
                Ok(chunk) => self.shown.extend(chunk),
                Err(error) => panic!("{error}: no {end:?} in {unseen:?}"),
            }
        }
    }

    fn types(&mut self, keys: &str) {
        self.keyboard.write_all(keys.as_bytes()).expect("typed");
    }

    /// The terminal's settings, printed before the command starts.
    fn before(&mut self) -> String {
        self.shows("\r\n").trim_end().to_owned()
    }

    /// What `stty` says is set while the command runs.
    fn set_now(&self) -> Vec<String> {
        fs::write(&self.asked, "").expect("asked");
        let told = self.asked.with_extension("told");
        let read = || fs::read_to_string(&told).unwrap_or_default();
        wait_until("the settings to be told", || read().contains("stty ended "));
        let all = read();
        assert!(all.contains("stty ended 0"), "{all}");
        all.split_whitespace().map(str::to_owned).collect()
    }

    /// How the command ended and the settings it left.
    fn after(mut self) -> (String, String) {
        self.shows("ended ");
        let status = self.shows("\r\n").trim_end().to_owned();
        let settings = without_pending_line(self.shows("\r\n").trim_end());
        assert!(self.child.wait().expect("ended").success());
        (status, settings)
    }
}

/// The settings `stty -g` gave, without the flag that asks for the typed line. That is no setting:
/// it stays on only until the next key, which a chat that ends at once may not see.
#[cfg(target_os = "macos")]
fn without_pending_line(settings: &str) -> String {
    const PENDIN: u32 = 0x2000_0000;
    let cleared = settings.split(':').map(|part| {
        let flags = part.strip_prefix("lflag=");
        flags
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map_or_else(
                || part.to_owned(),
                |flags| format!("lflag={:x}", flags & !PENDIN),
            )
    });
    cleared.collect::<Vec<_>>().join(":")
}

#[cfg(target_os = "macos")]
#[test]
fn shows_the_typed_line_again_after_messages_and_sends_all_of_it() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_terminal("hi");
    let mut chat = InTerminal::start(&receiving, &["chat", "sam"]);
    let before = chat.before();
    chat.shows(" sam: hi");

    chat.types("half a li");
    chat.shows("half a li");
    receiving.sam_writes("bye");
    receiving.sam_writes("really bye");
    chat.shows(" sam: really bye");
    thread::sleep(Duration::from_secs(1));
    // The request to show the line follows the text.
    thread::sleep(Duration::from_millis(500));
    // Editing lines and showing what is typed stay with the system.
    let during = chat.set_now();
    assert!(during.iter().any(|word| word == "icanon"), "{during:?}");
    assert!(during.iter().any(|word| word == "echo"), "{during:?}");
    assert_eq!(sam_read(&receiving), Vec::<String>::new());
    chat.types("ne\r");

    // What the next keys bring, before the line is shown as `me`.
    let at_the_next_key = chat.shows("\r\u{1b}[K[sam]");
    assert!(at_the_next_key.contains("half a li"), "{at_the_next_key:?}");
    chat.shows(" me: half a line");
    wait_until("the text to go out", || {
        sam_read(&receiving) == ["half a line"]
    });
    chat.types("/quit\r");
    assert_eq!(chat.after(), ("0".to_owned(), before));
}

#[cfg(target_os = "macos")]
#[test]
fn leaves_the_terminal_as_it_was_and_sends_nothing_when_interrupted() {
    let mut receiving = Receiving::start(TWO_APPS);
    receiving.leave_for_terminal("hi");
    let mut chat = InTerminal::start(&receiving, &["chat", "sam"]);
    let before = chat.before();
    chat.shows(" sam: hi");

    chat.types("half");
    chat.shows("half");
    // Ctrl-C.
    chat.types("\u{3}");

    assert_eq!(chat.after(), ("130".to_owned(), before));
    assert_eq!(sam_read(&receiving), Vec::<String>::new());
}
