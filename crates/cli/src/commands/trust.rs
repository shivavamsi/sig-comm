//! Approving a contact or a group: shows who, and asks before anything is saved. A phone number is
//! only explained, because Signal cannot turn one into an account ID.

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::trust::{ContactEntry, GroupCheck, GroupEntry, SafetyCheck};
use sig_comm_core::group::GroupId;
use sig_comm_core::link::AccountId;
use sig_comm_core::phone_number::PhoneNumber;
use sig_comm_core::safe_text::printable;

use crate::commands::{
    OWN_ACCOUNT, Outcome, agreed, confirmation, grouped, members_listed, needs_a_terminal,
};
use crate::terminal::{Terminal, YES};

fn question(check: &SafetyCheck) -> String {
    let still_suspended = if check.is_suspended {
        "This account is suspended and stays so until `verify`.\n"
    } else {
        ""
    };
    let to_compare = check.safety_number.as_deref().map_or_else(
        || OWN_ACCOUNT.to_owned(),
        |safety_number| {
            format!(
                "Safety number:\n{}{still_suspended}\
                 Compare the number with the one on your contact's phone, if you can.\n",
                grouped(safety_number),
            )
        },
    );
    format!(
        "Account ID: {}\nName:       {}\n{to_compare}Type {YES} to trust this account: ",
        printable(&check.account_id),
        printable(&check.alias),
    )
}

fn trusted(contact: &ContactEntry) -> String {
    let alias = printable(&contact.alias);
    if contact.is_suspended {
        format!(
            "{alias} is trusted but still suspended.\nNext: compare the safety number, then run \
             `sudo sig-comm verify {alias}`.\n"
        )
    } else {
        format!("{alias} is trusted.\n")
    }
}

/// What the number's owner has to do first. The number itself goes nowhere.
fn explain_number(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    // Asks only for the status, which the daemon tells nobody but the administrator.
    Ok(match client.request(&Request::Status {})? {
        Answer::Ok { .. } => Outcome::Completed(
            "Nothing was trusted. Signal's software cannot find an account by its number.\n\
             Next: ask the contact to write first, then find their account ID with \
             `sudo sig-comm pending` and run `sudo sig-comm trust contact <account ID> --as \
             <name>`.\n"
                .to_owned(),
        ),
        Answer::Refused { reason, next_step } => Outcome::refused(&reason, &next_step),
        Answer::Confirm { .. } | Answer::Show { .. } => Outcome::NoUsableAnswer,
    })
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn contact(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
    who: &str,
    alias: &str,
) -> Result<Outcome, ClientError> {
    if AccountId::parse(who).is_none() {
        return if PhoneNumber::parse(who).is_some() {
            explain_number(client)
        } else {
            Ok(Outcome::refused(
                "that is neither an account ID nor a phone number.",
                "Give an account ID from `sudo sig-comm pending`, or a number as `+`, the country \
                 code and the remaining digits with nothing else, for example +14155550123.",
            ))
        };
    }
    if !terminal.is_interactive() {
        return Ok(needs_a_terminal());
    }
    let request = Request::TrustContact {
        account_id: who.to_owned(),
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
    Ok(Outcome::of(answer, ContactEntry::from_value, |contact| {
        trusted(&contact)
    }))
}

fn group_question(check: &GroupCheck) -> String {
    let alias = printable(&check.alias);
    format!(
        "Group ID: {}\nTitle:    {}\nName:     {alias}\n{}\
         Their messages reach the apps that have {alias}, and those apps may write to all of them.\n\
         Type {YES} to trust this group: ",
        printable(&check.group_id),
        printable(&check.title),
        members_listed(&check.members),
    )
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn group(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
    group_id: &str,
    alias: &str,
) -> Result<Outcome, ClientError> {
    if GroupId::as_written(group_id).is_none() {
        return Ok(Outcome::refused(
            "that is not a group ID.",
            "Copy the group ID from `sudo sig-comm pending`.",
        ));
    }
    if !terminal.is_interactive() {
        return Ok(needs_a_terminal());
    }
    let request = Request::TrustGroup {
        group_id: group_id.to_owned(),
        alias: alias.to_owned(),
    };
    let answer = match client.request(&request)? {
        Answer::Confirm { token, details } => {
            let Ok(check) = GroupCheck::from_value(details) else {
                return Ok(Outcome::NoUsableAnswer);
            };
            let is_accepted = agreed(terminal, &group_question(&check));
            client.confirm(&confirmation(token, is_accepted))?
        }
        answer => answer,
    };
    Ok(Outcome::of(answer, GroupEntry::from_value, |group| {
        format!(
            "{} is trusted, with {} members.\n",
            printable(&group.alias),
            group.member_count,
        )
    }))
}
