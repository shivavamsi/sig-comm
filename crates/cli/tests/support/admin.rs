//! A stand-in for the daemon on the administrator's socket, and a terminal that types.

#![allow(clippy::panic, reason = "a test fails by panicking")]

use std::collections::VecDeque;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::fd::BorrowedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, JoinHandle};

use sig_comm_cli::commands::Outcome;
use sig_comm_cli::terminal::Terminal;
use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Details, to_line};
use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault};

pub const ACCOUNT: &str = "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809";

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

pub struct Base(pub PathBuf);

impl Base {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc-t{}-{number}", std::process::id()));
        fs::create_dir_all(path.join("run")).expect("folders");
        Self(path)
    }

    pub fn socket(&self) -> PathBuf {
        self.0.join("run/control.sock")
    }

    pub fn run(&self, arguments: &[&str]) -> Output {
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

/// A daemon stand-in. It gives one answer for each line from the client, and reports the lines it
/// was sent.
pub fn daemon(socket: &Path, answers: Vec<Answer>) -> JoinHandle<Vec<String>> {
    let listener = UnixListener::bind(socket).expect("bound");
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accepted");
        let mut lines = BufReader::new(stream.try_clone().expect("cloned")).lines();
        let mut received = Vec::new();
        for answer in answers {
            let Some(Ok(line)) = lines.next() else {
                return received;
            };
            received.push(line);
            send(&mut stream, &answer);
        }
        let _left = stream.shutdown(Shutdown::Write);
        received.extend(lines.map_while(Result::ok));
        received
    })
}

fn send(stream: &mut UnixStream, answer: &Answer) {
    // The client may have left.
    let _left = stream.write_all(&to_line(answer));
}

pub struct FakeTerminal {
    pub is_interactive: bool,
    pub written: String,
    pub typed: VecDeque<&'static str>,
}

impl FakeTerminal {
    pub fn typing(typed: &[&'static str]) -> Self {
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

/// Runs a command against a daemon that gives these answers, and reports what it was sent.
pub fn converse<Run>(
    answers: Vec<Answer>,
    command: Run,
) -> (Result<Outcome, ClientError>, Vec<String>)
where
    Run: FnOnce(&mut ControlClient) -> Result<Outcome, ClientError>,
{
    let base = Base::new();
    let served = daemon(&base.socket(), answers);
    let user = fs::metadata(&base.0).map(|folder| {
        use std::os::unix::fs::MetadataExt;
        folder.uid()
    });
    let user = user.expect("a folder");
    let mut client = ControlClient::connect(&base.socket(), user, &Trusting(user)).expect("daemon");
    let outcome = command(&mut client);
    drop(client);
    (outcome, served.join().expect("served"))
}

pub fn done(result: Details) -> Answer {
    Answer::Ok { result }
}

pub fn completed(outcome: Result<Outcome, ClientError>) -> String {
    match outcome {
        Ok(Outcome::Completed(text)) => text,
        other => panic!("not completed: {other:?}"),
    }
}
