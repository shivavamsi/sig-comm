use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;

use sig_comm_contract::request::Request;
use sig_comm_contract::response::Accepted;
use sig_comm_core::name::Name;
use sig_comm_core::safe_text::printable;

use crate::commands::send::LONGEST_TEXT_BYTES;
use crate::messaging_session::{Arrived, Failure, Next, Session, Typed};

/// Ends the chat when typed. A received text that says it is only shown.
const QUIT: &str = "/quit";

fn typed_line(input: &mut impl BufRead) -> Typed {
    let mut line = Vec::new();
    let limit = u64::try_from(LONGEST_TEXT_BYTES + 1).unwrap_or(u64::MAX);
    match input.by_ref().take(limit).read_until(b'\n', &mut line) {
        Ok(0) | Err(_) => return Typed::End,
        Ok(_) => {}
    }
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    // Then no newline was among what was read, and the rest of the line is passed over.
    if line.len() > LONGEST_TEXT_BYTES {
        return match input.skip_until(b'\n') {
            Ok(_) => Typed::TooLong,
            Err(_) => Typed::End,
        };
    }
    String::from_utf8(line).map_or(Typed::NotText, Typed::Line)
}

/// Reads one line each time the chat asks for one, so that no more than one ever waits.
fn read_typed(input: impl Read, lines: &SyncSender<Arrived>, wanted: &Receiver<()>) {
    let mut input = BufReader::new(input);
    while wanted.recv().is_ok() {
        let typed = typed_line(&mut input);
        let is_over = matches!(typed, Typed::End);
        if lines.send(Arrived::Typed(typed)).is_err() || is_over {
            return;
        }
    }
}

/// Shows what waits in `chat`, then sends each line typed until `/quit` or the end of input,
/// and shows what arrives meanwhile. The session was opened for that chat alone.
///
/// # Errors
/// Fails when the connection closes, an event cannot be written or a send's outcome is unknown,
/// and at the end when a typed line was not sent.
pub fn run(
    mut session: Session,
    chat: &Name,
    input: impl Read + Send + 'static,
    output: &mut dyn Write,
    errors: &mut dyn Write,
) -> Result<(), Failure> {
    session.replay(output)?;
    let (want, wanted) = sync_channel(1);
    let lines = session.typed_lines();
    thread::spawn(move || read_typed(input, &lines, &wanted));
    let mut is_all_sent = true;
    loop {
        // Fails once input has ended, and then the end has already arrived.
        let _ended = want.try_send(());
        let typed = loop {
            if let Next::Typed(typed) = session.follow(output)? {
                break typed;
            }
        };
        let refusal = match typed {
            Typed::End => break,
            Typed::Line(line) if line == QUIT => break,
            Typed::Line(line) if line.is_empty() => None,
            Typed::Line(line) => send(&mut session, chat, &line, output)?,
            Typed::TooLong => Some("the line is too long"),
            Typed::NotText => Some("the line is not text"),
        };
        if let Some(why) = refusal {
            is_all_sent = false;
            writeln!(errors, "Not sent: {why}").map_err(|_cause| Failure::Output)?;
        }
    }
    is_all_sent.then_some(()).ok_or(Failure::NotAllSent)
}

/// Sends one line. The reason comes back when the daemon refuses it.
fn send(
    session: &mut Session,
    chat: &Name,
    line: &str,
    output: &mut dyn Write,
) -> Result<Option<&'static str>, Failure> {
    let request = session.send_request(chat, line)?;
    match session.ask::<Accepted>(Request::Send(request)) {
        Ok(accepted) => writeln!(output, "queued {}", printable(&accepted.send_id))
            .and_then(|()| output.flush())
            .map(|()| None)
            .map_err(|_cause| Failure::Output),
        Err(Failure::Refused(refusal)) => Ok(Some(refusal.reason())),
        Err(Failure::Closed) => Err(Failure::Unknown),
        Err(other) => Err(other),
    }
}
