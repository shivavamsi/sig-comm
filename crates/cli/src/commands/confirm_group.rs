//! Approving who a message to a group reaches, after the group changed.

use std::fmt::Write as _;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::trust::{AudienceCheck, GroupEntry};
use sig_comm_core::safe_text::printable;

use crate::commands::{Outcome, agreed, confirmation, members_listed, needs_a_terminal};
use crate::terminal::{Terminal, YES};

fn question(check: &AudienceCheck) -> String {
    let mut text = format!(
        "Name: {}\n{}",
        printable(&check.alias),
        members_listed(&check.members)
    );
    for (heading, accounts) in [("Joined", &check.joined), ("Left", &check.left)] {
        if accounts.is_empty() {
            continue;
        }
        let _written = writeln!(text, "{heading} since the last approval:");
        for account in accounts {
            let _written = writeln!(text, "  {}", printable(account));
        }
    }
    if check.has_unexplained_revision {
        text.push_str(
            "The group also changed in ways these do not explain. Someone may have left and \
             joined again.\n",
        );
    }
    let _written = write!(text, "Type {YES} to send to these members: ");
    text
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
    let request = Request::ConfirmGroup {
        alias: alias.to_owned(),
    };
    let answer = match client.request(&request)? {
        Answer::Confirm { token, details } => {
            let Ok(check) = AudienceCheck::from_value(details) else {
                return Ok(Outcome::NoUsableAnswer);
            };
            let is_accepted = agreed(terminal, &question(&check));
            client.confirm(&confirmation(token, is_accepted))?
        }
        answer => answer,
    };
    Ok(Outcome::of(answer, GroupEntry::from_value, |group| {
        format!(
            "Messages to {} go to its {} members again. Sends that were cancelled are not sent \
             again.\n",
            printable(&group.alias),
            group.member_count,
        )
    }))
}
