//! What each command says once the daemon has answered it.

pub mod chat;
pub mod confirm_group;
pub mod inbox;
pub mod install;
pub mod link;
pub mod list;
pub mod listen;
pub mod pending;
pub mod reload;
pub mod rename;
pub mod send;
pub mod status;
pub mod trust;
pub mod uninstall;
pub mod untrust;
pub mod upgrade;
pub mod verify;

use sig_comm_contract::reload::Withdrawal;
use std::fmt::Write as _;

use sig_comm_contract::control::{Answer, Confirmation, Details, Malformed};
use sig_comm_contract::trust::MemberEntry;
use sig_comm_core::safe_text::printable;

use crate::terminal::{Terminal, YES};

/// Signal's apps show a safety number in groups of five digits, four to a line.
/// Said where a safety number would be.
const OWN_ACCOUNT: &str = "This is your own account: its chat is Signal's Note to Self. There is \
                           no safety number to compare.\n";

const DIGITS_IN_A_GROUP: usize = 5;
const GROUPS_IN_A_LINE: usize = 4;

/// How a command ended, in the words for the terminal.
#[derive(Debug)]
pub enum Outcome {
    Completed(String),
    Refused(String),
    NoUsableAnswer,
}

impl Outcome {
    fn refused(reason: &str, next_step: &str) -> Self {
        Self::Refused(format!(
            "Refused: {}\nNext: {}\n",
            printable(reason),
            printable(next_step)
        ))
    }

    /// The daemon has one thing to say, which `shown` puts into words.
    fn of<Message>(
        answer: Answer,
        read: impl FnOnce(Details) -> Result<Message, Malformed>,
        shown: impl FnOnce(Message) -> String,
    ) -> Self {
        match answer {
            Answer::Ok { result } => read(result).map_or(Self::NoUsableAnswer, |message| {
                Self::Completed(shown(message))
            }),
            Answer::Refused { reason, next_step } => Self::refused(&reason, &next_step),
            Answer::Confirm { .. } | Answer::Show { .. } => Self::NoUsableAnswer,
        }
    }
}

/// What the daemon says a change took back, one line for each kind, or nothing when it says none.
fn taken_back(result: Details) -> Result<String, Malformed> {
    if result == Details::Null {
        return Ok(String::new());
    }
    Ok(told_of(&Withdrawal::from_value(result)?))
}

fn told_of(withdrawn: &Withdrawal) -> String {
    let counted = |number: u64, one: &str| {
        let ending = if number == 1 { "" } else { "s" };
        format!("{number} {one}{ending}")
    };
    let mut told = String::new();
    if withdrawn.discarded_messages > 0 {
        let messages = counted(withdrawn.discarded_messages, "message");
        told = format!("Discarded {messages} that no app had taken over.\n");
    }
    if withdrawn.stopped_sends > 0 {
        let sends = counted(withdrawn.stopped_sends, "send");
        // Writing to a string cannot fail.
        let _written = writeln!(told, "Stopped {sends}.");
    }
    if !withdrawn.uncertain_sends.is_empty() {
        let named = printable(&withdrawn.uncertain_sends.join(", "));
        let not_again = if withdrawn.uncertain_sends.len() == 1 {
            "It is"
        } else {
            "They are"
        };
        let _written = writeln!(
            told,
            "Signal may have taken {named}. {not_again} not sent again."
        );
    }
    told
}

fn needs_a_terminal() -> Outcome {
    Outcome::refused(
        "this asks for a decision, so it runs only on a terminal.",
        "Run it directly, without pipes or redirection.",
    )
}

/// Every member on a line of their own, with what sets them apart.
fn members_listed(members: &[MemberEntry]) -> String {
    let mut text = format!("Members ({}):\n", members.len());
    for member in members {
        let _written = write!(text, "  {}", printable(&member.account_id));
        if let Some(alias) = &member.alias {
            let _written = write!(text, "  {}", printable(alias));
        }
        let marks = [
            (member.is_this_account, "this account"),
            (member.is_administrator, "administrator"),
            (member.is_suspended, "suspended"),
            (member.is_revoked, "removed contact"),
        ];
        for (_, mark) in marks.iter().filter(|(applies, _)| *applies) {
            let _written = write!(text, "  [{mark}]");
        }
        text.push('\n');
    }
    if members.iter().any(|member| member.is_revoked) {
        text.push_str(
            "A removed contact reads what is sent to the group, and still cannot reach an app.\n",
        );
    }
    text
}

/// Writes the question and reads whether the answer is yes. A terminal that cannot be written
/// says no, because the question was not seen.
fn agreed(terminal: &mut impl Terminal, question: &str) -> bool {
    terminal.write(question).is_ok() && terminal.read_line().is_some_and(|line| line.trim() == YES)
}

fn confirmation(token: String, is_accepted: bool) -> Confirmation {
    Confirmation {
        token,
        accepted: is_accepted,
    }
}

fn grouped(safety_number: &str) -> String {
    let digits: Vec<char> = printable(safety_number).chars().collect();
    let groups: Vec<String> = digits
        .chunks(DIGITS_IN_A_GROUP)
        .map(|group| group.iter().collect())
        .collect();
    let mut text = String::new();
    for line in groups.chunks(GROUPS_IN_A_LINE) {
        // Writing to a string cannot fail.
        let _written = writeln!(text, "  {}", line.join(" "));
    }
    text
}
