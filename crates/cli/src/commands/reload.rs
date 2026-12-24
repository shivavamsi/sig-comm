use std::fmt::Write as _;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::reload::{OneAttempt, Removal};
use sig_comm_core::safe_text::printable;

use crate::commands::{Outcome, agreed, confirmation, needs_a_terminal, taken_back, told_of};
use crate::terminal::{Terminal, YES};

fn question(removal: &Removal) -> String {
    let mut question = "This removes apps that have not taken over all that waits for them. \
                        It is discarded for good.\n"
        .to_owned();
    for removed in &removal.apps {
        let events = if removed.waiting_events == 1 {
            "event"
        } else {
            "events"
        };
        // Writing to a string cannot fail.
        let _written = writeln!(
            question,
            "  {}: {} waiting {events}",
            printable(&removed.app),
            removed.waiting_events
        );
    }
    let _written = write!(question, "Type {YES} to remove them: ");
    question
}

const RELOADED: &str = "Settings reloaded.\n";
const HELD: &str = "Settings reloaded. Sending stays held.\n";

/// Asks whether to attempt one send in spite of the verification. The settings are reloaded by
/// now, whatever is answered.
fn one_attempt(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
    token: String,
    told: &str,
) -> Result<Outcome, ClientError> {
    if !terminal.is_interactive() {
        return Ok(Outcome::Completed(format!(
            "Settings reloaded. Sending is held: run this on a terminal to allow one attempt.\n\
             {told}"
        )));
    }
    let question = format!(
        "{told}Signal asked for a verification, so sending is held. Once you have done what \
         Signal asks, one message may be attempted.\nType {YES} to attempt one: "
    );
    let is_accepted = agreed(terminal, &question);
    let answer = client.confirm(&confirmation(token, is_accepted))?;
    Ok(match answer {
        _ if !is_accepted => Outcome::Completed(HELD.to_owned()),
        Answer::Ok { .. } => Outcome::Completed(RELOADED.to_owned()),
        Answer::Refused { reason, next_step } => Outcome::refused(&reason, &next_step),
        Answer::Confirm { .. } | Answer::Show { .. } => Outcome::NoUsableAnswer,
    })
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
) -> Result<Outcome, ClientError> {
    let request = Request::Reload {};
    let answer = match client.request(&request)? {
        // Asked only when something would be discarded, so that scripts can reload otherwise.
        Answer::Confirm { token, details } => {
            if let Ok(asked) = OneAttempt::from_value(details.clone()) {
                return one_attempt(client, terminal, token, &told_of(&asked.withdrawn));
            }
            if !terminal.is_interactive() {
                return Ok(needs_a_terminal());
            }
            let Ok(removal) = Removal::from_value(details) else {
                return Ok(Outcome::NoUsableAnswer);
            };
            let is_accepted = agreed(terminal, &question(&removal));
            client.confirm(&confirmation(token, is_accepted))?
        }
        answer => answer,
    };
    Ok(Outcome::of(answer, taken_back, |told| {
        format!("{RELOADED}{told}")
    }))
}
