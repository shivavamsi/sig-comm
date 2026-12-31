use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;
use std::time::SystemTime;

use sig_comm_contract::request::Request;
use sig_comm_contract::response::Accepted;
use sig_comm_core::name::Name;
use sig_comm_core::safe_text::printable;

use crate::commands::send::LONGEST_TEXT_BYTES;
use crate::display;
use crate::messaging_session::{Arrived, Failure, Next, Session, Typed};

/// Ends the chat when typed. A received text that says it is only shown.
const QUIT: &str = "/quit";
/// Goes to the start of the row and erases it.
const CLEAR_ROW: &[u8] = b"\r\x1b[K";

/// The output of a chat in a terminal, where a line may be half typed. Each text starts on a
/// cleared row, and once it is flushed the system is asked to show that line again. The line
/// itself never comes to this program.
#[derive(Debug)]
pub struct AboveTyping<Output, ShowAgain> {
    output: Output,
    show_typed_line_again: ShowAgain,
    has_unflushed_text: bool,
}

impl<Output: Write, ShowAgain: FnMut()> AboveTyping<Output, ShowAgain> {
    pub const fn new(output: Output, show_typed_line_again: ShowAgain) -> Self {
        Self {
            output,
            show_typed_line_again,
            has_unflushed_text: false,
        }
    }
}

impl<Output: Write, ShowAgain: FnMut()> Write for AboveTyping<Output, ShowAgain> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if !self.has_unflushed_text {
            self.output.write_all(CLEAR_ROW)?;
            self.has_unflushed_text = true;
        }
        self.output.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()?;
        if mem::take(&mut self.has_unflushed_text) {
            (self.show_typed_line_again)();
        }
        Ok(())
    }
}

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
            writeln!(errors, "Not sent: {why}")
                .and_then(|()| errors.flush())
                .map_err(|_cause| Failure::Output)?;
        }
    }
    is_all_sent.then_some(()).ok_or(Failure::NotAllSent)
}

/// The date and time of day now, as a received text is stamped.
fn now() -> String {
    let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let milliseconds = since_1970.map_or(0, |since| since.as_millis());
    display::local_time(u64::try_from(milliseconds).unwrap_or(u64::MAX))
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
        Ok(accepted) => {
            let own = display::line(&chat.to_string(), &now(), "me", line);
            let send_id = printable(&accepted.send_id);
            writeln!(output, "{own}\nqueued {send_id}")
                .and_then(|()| output.flush())
                .map(|()| None)
                .map_err(|_cause| Failure::Output)
        }
        Err(Failure::Refused(refusal)) => Ok(Some(refusal.reason())),
        Err(Failure::Closed) => Err(Failure::Unknown),
        Err(other) => Err(other),
    }
}
