//! Verifying an identity, of a contact or of a suspended group member: a changed one is trusted
//! again only after the administrator has compared the safety number some other way.

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::trust::{SafetyCheck, Verified};
use sig_comm_core::safe_text::printable;

use crate::commands::{Outcome, agreed, confirmation, grouped, needs_a_terminal};
use crate::terminal::{Terminal, YES};

fn question(check: &SafetyCheck) -> String {
    format!(
        "{} is suspended, because their identity changed. Someone else may be writing as them.\n\
         Safety number now:\n{}\
         Compare it with the one on their phone, in person or in a call and not over \
         Signal.\nType {YES} only if the numbers are the same: ",
        printable(&check.alias),
        // Only the own account has none, and it is never verified.
        grouped(check.safety_number.as_deref().unwrap_or_default()),
    )
}

fn verified(outcome: &Verified) -> String {
    let alias = printable(&outcome.alias);
    if outcome.has_resumed {
        format!("{alias} is verified and no longer suspended.\n")
    } else {
        format!(
            "The identity of {alias} has not changed. Safety number:\n{}",
            grouped(&outcome.safety_number)
        )
    }
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
    alias: &str,
) -> Result<Outcome, ClientError> {
    if !terminal.is_interactive() {
        return Ok(needs_a_terminal());
    }
    let request = Request::Verify {
        alias: alias.to_owned(),
    };
    let answer = match client.request(&request)? {
        Answer::Confirm { token, details } => {
            let Ok(check) = SafetyCheck::from_value(details) else {
                return Ok(Outcome::NoUsableAnswer);
            };
            let is_accepted = agreed(terminal, &question(&check));
            client.confirm(&confirmation(token, is_accepted))?
        }
        answer => answer,
    };
    Ok(Outcome::of(answer, Verified::from_value, |outcome| {
        verified(&outcome)
    }))
}
