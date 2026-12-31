//! Asks a system program a question, without a shell or environment, and gives up on one that does
//! not answer.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const LONGEST_ANSWER_BYTES: u64 = 4_096;

/// The output of a program that succeeds within `time_limit`. An answer that is too long to take
/// whole counts as none.
pub(crate) fn answer_of(
    program: &Path,
    arguments: &[&str],
    time_limit: Duration,
) -> Option<String> {
    let deadline = Instant::now() + time_limit;
    let mut child = Command::new(program)
        .args(arguments)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let answer = answer_before(&mut child, deadline);
    // Ends a program that is still running. Both calls fail harmlessly once it has been waited for.
    let _already_exited = child.kill();
    let _already_waited = child.wait();
    answer
}

/// Whether a program ends successfully within `time_limit`. What it prints is not read.
pub(crate) fn succeeds(program: &Path, arguments: &[&str], time_limit: Duration) -> bool {
    exit_code_of(program, arguments, time_limit) == Some(0)
}

/// What a program ended with, or nothing when it did not start or end within `time_limit`. What it
/// prints is not read.
pub(crate) fn exit_code_of(
    program: &Path,
    arguments: &[&str],
    time_limit: Duration,
) -> Option<i32> {
    exit_code_with_input(program, arguments, Stdio::null(), time_limit)
}

/// As [`exit_code_of`], for a program that works on what it is given as input.
pub(crate) fn exit_code_with_input(
    program: &Path,
    arguments: &[&str],
    input: Stdio,
    time_limit: Duration,
) -> Option<i32> {
    let deadline = Instant::now() + time_limit;
    let started = Command::new(program)
        .args(arguments)
        .env_clear()
        .stdin(input)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let mut child = started.ok()?;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => break None,
        }
    };
    // Ends a program that is still running. Both calls fail harmlessly once it has been waited for.
    let _already_exited = child.kill();
    let _already_waited = child.wait();
    code
}

/// The output is read on another thread, because a program that does not answer must not stop the
/// caller.
fn answer_before(child: &mut Child, deadline: Instant) -> Option<String> {
    let output = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut text = String::new();
        let read = output
            .take(LONGEST_ANSWER_BYTES + 1)
            .read_to_string(&mut text);
        let _caller_gave_up = sender.send(read.map(|_| text));
    });
    let remaining = deadline.saturating_duration_since(Instant::now());
    let text = receiver.recv_timeout(remaining).ok()?.ok()?;
    if text.len() as u64 > LONGEST_ANSWER_BYTES {
        return None;
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success().then_some(text),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => return None,
        }
    }
}
