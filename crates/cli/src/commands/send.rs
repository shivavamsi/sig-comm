use std::io::Read;
use std::time::Duration;

use sig_comm_contract::request::{Request, SendRequest};
use sig_comm_contract::response::Accepted;
use sig_comm_core::limits::CLIENT_ID_WINDOW;
use sig_comm_core::name::Name;

use crate::messaging_session::{Failure, Session};

/// As much as one send can carry.
pub const LONGEST_TEXT_BYTES: usize = 10_240;

const EMPTY: &str = "there is no text to send";
const TOO_LONG: &str = "the text is too long to send";

fn checked(text: String) -> Result<String, Failure> {
    match text.len() {
        0 => Err(Failure::Input(EMPTY)),
        length if length > LONGEST_TEXT_BYTES => Err(Failure::Input(TOO_LONG)),
        _ => Ok(text),
    }
}

/// The text given on the command line, or all of `input` without its last newline.
///
/// # Errors
/// Refuses no text, too much of it and what is not UTF-8.
pub fn text_from(given: Option<String>, input: impl Read) -> Result<String, Failure> {
    if let Some(text) = given {
        return checked(text);
    }
    // One byte for the newline that is taken off, and one that shows there is more.
    let limit = u64::try_from(LONGEST_TEXT_BYTES + 2).unwrap_or(u64::MAX);
    let mut bytes = Vec::new();
    input
        .take(limit)
        .read_to_end(&mut bytes)
        .map_err(|_cause| Failure::Input("the text could not be read"))?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.len() > LONGEST_TEXT_BYTES {
        return Err(Failure::Input(TOO_LONG));
    }
    let text =
        String::from_utf8(bytes).map_err(|_cause| Failure::Input("the text is not UTF-8"))?;
    checked(text)
}

/// Queues one text and gives its send ID. What waits for the terminal stays waiting.
///
/// When the answer is lost it asks once more, with the same client ID, only under the same scope
/// and only while the daemon is sure to remember it, so that no second message is ever made.
/// `uptime` has to count the time the computer sleeps.
///
/// # Errors
/// Fails when the send is refused, or its outcome cannot be known.
pub fn run(
    mut open: impl FnMut() -> Result<Session, Failure>,
    uptime: impl Fn() -> Option<Duration>,
    chat: &Name,
    text: &str,
) -> Result<String, Failure> {
    let mut session = open()?;
    let request: SendRequest = session.send_request(chat, text)?;
    let asked_at = uptime();
    match session.ask::<Accepted>(Request::Send(request.clone())) {
        Err(Failure::Closed) => drop(session),
        answered => return answered.map(|accepted| accepted.send_id),
    }
    let mut again = open().map_err(|_cause| Failure::Unknown)?;
    if again.scope_id() != request.scope_id.as_str() {
        return Err(Failure::Unknown);
    }
    // Looked at last, so that as little as possible lies between this and the second ask.
    let is_remembered = asked_at
        .zip(uptime())
        .and_then(|(asked_at, now)| now.checked_sub(asked_at))
        .is_some_and(|passed| passed < CLIENT_ID_WINDOW);
    if !is_remembered {
        return Err(Failure::Unknown);
    }
    // A refusal now says nothing about the first attempt, which may have been accepted.
    again
        .ask::<Accepted>(Request::Send(request))
        .map(|accepted| accepted.send_id)
        .map_err(|_cause| Failure::Unknown)
}
