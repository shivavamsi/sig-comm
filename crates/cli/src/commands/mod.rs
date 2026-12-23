//! What each command says once the daemon has answered it.

pub mod link;
pub mod list;
pub mod pending;
pub mod reload;
pub mod status;
pub mod trust;
pub mod untrust;
pub mod verify;

use std::fmt::Write as _;

use sig_comm_contract::control::{Answer, Confirmation, Details, Malformed};
use sig_comm_core::safe_text::printable;

use crate::terminal::{Terminal, YES};

/// Signal's apps show a safety number in groups of five digits, four to a line.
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

fn needs_a_terminal() -> Outcome {
    Outcome::refused(
        "this asks for a decision, so it runs only on a terminal.",
        "Run it directly, without pipes or redirection.",
    )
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
