//! Linking: draws the code, asks before anything is retired or accepted, and says what came of it.

use std::fmt::Write as _;
use std::io;

use qrcode::render::unicode::Dense1x2;
use qrcode::{EcLevel, QrCode};
use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Confirmation, Request};
use sig_comm_contract::link::{LinkDetails, LinkResult, Retirement};
use sig_comm_core::limits::{LINK_CLIENT_TIME_LIMIT, LINK_CODE_LIFETIME};
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;
use crate::terminal::{Terminal, YES};

/// Empties the screen, so that only the code now on offer can be scanned.
const CLEAR_SCREEN: &str = "\u{1b}[2J\u{1b}[H";
/// Black on white reads the same on a dark and a light terminal.
const BLACK_ON_WHITE: &str = "\u{1b}[30;107m";
const PLAIN: &str = "\u{1b}[0m";

/// The command cannot go on. Leaving makes the daemon give the attempt up.
struct Unwritable;

impl From<io::Error> for Unwritable {
    fn from(_cause: io::Error) -> Self {
        Self
    }
}

fn retired_counts(retirement: Retirement) -> String {
    format!(
        "  approved contacts and groups: {}\n  waiting events: {}\n  unfinished sends: {}\n",
        retirement.approvals, retirement.waiting_events, retirement.unfinished_sends
    )
}

fn draw(code: &str, seconds_left: u64) -> Option<String> {
    // A screen is not scratched or torn, so the least error correction gives the smallest code.
    let image = QrCode::with_error_correction_level(code, EcLevel::L)
        .ok()?
        .render::<Dense1x2>()
        .build();
    let mut screen =
        format!("{CLEAR_SCREEN}Scan with Signal on the phone: Settings, Linked devices.\n");
    for line in image.lines() {
        // Writing to a string cannot fail.
        let _written = writeln!(screen, "{BLACK_ON_WHITE}{line}{PLAIN}");
    }
    let _written = writeln!(
        screen,
        "{} min {} s left. A new code every {} seconds. Ctrl-C cancels.\n\
         If the code is cut off, make the window taller or the text smaller.",
        seconds_left / 60,
        seconds_left % 60,
        LINK_CODE_LIFETIME.as_secs(),
    );
    Some(screen)
}

/// What is asked before the daemon goes on. Nothing for a stage that asks nothing.
fn question(details: LinkDetails) -> Option<String> {
    match details {
        LinkDetails::Retirement(retirement) => Some(format!(
            "\nLinking again retires what the current link holds:\n{}This cannot be undone.\n\
             Type {YES} to continue: ",
            retired_counts(retirement)
        )),
        LinkDetails::Account {
            phone_number,
            account_id,
            retirement,
        } => {
            let retired = retirement.map_or_else(String::new, |retirement| {
                format!("Linking it retires:\n{}", retired_counts(retirement))
            });
            Some(format!(
                "\nThe phone offers this account:\n  Phone number: {}\n  Account ID:   {}\n\
                 {retired}After you confirm, Ctrl-C no longer cancels. If this command ends before \
                 it says linked, run `sudo sig-comm status`, and on the phone remove a device under \
                 Linked devices that is not in use.\nType {YES} to link it: ",
                printable(&phone_number),
                printable(&account_id),
            ))
        }
        LinkDetails::Scan { .. } | LinkDetails::Registering => None,
    }
}

/// What is shown while the daemon goes on. Nothing for a stage that is a question.
fn notice(details: LinkDetails) -> Option<String> {
    match details {
        LinkDetails::Scan { code, seconds_left } => draw(&code, seconds_left),
        LinkDetails::Registering => Some("Adding this device. This takes a moment.\n".to_owned()),
        LinkDetails::Retirement(_) | LinkDetails::Account { .. } => None,
    }
}

fn linked(result: &LinkResult) -> Outcome {
    Outcome::Completed(format!(
        "Linked to {} (account ID {}).\nNext: ask a contact to send you a message, then run \
         `sudo sig-comm pending`.\n",
        printable(&result.phone_number),
        printable(&result.account_id),
    ))
}

fn follow(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
) -> Result<Result<Outcome, ClientError>, Unwritable> {
    let request = Request::Link {};
    let mut next = client.request(&request);
    loop {
        let answer = match next {
            Ok(answer) => answer,
            Err(error) => return Ok(Err(error)),
        };
        next = match answer {
            Answer::Show { details } => {
                let Some(text) = LinkDetails::from_value(details).ok().and_then(notice) else {
                    return Ok(Ok(Outcome::NoUsableAnswer));
                };
                terminal.write(&text)?;
                client.next_answer()
            }
            Answer::Confirm { token, details } => {
                let Some(text) = LinkDetails::from_value(details).ok().and_then(question) else {
                    return Ok(Ok(Outcome::NoUsableAnswer));
                };
                terminal.write(&text)?;
                let accepted = terminal.read_line().is_some_and(|line| line.trim() == YES);
                client.confirm(&Confirmation { token, accepted })
            }
            Answer::Ok { result } => {
                return Ok(Ok(LinkResult::from_value(result)
                    .map_or(Outcome::NoUsableAnswer, |result| linked(&result))));
            }
            Answer::Refused { reason, next_step } => {
                return Ok(Ok(Outcome::refused(&reason, &next_step)));
            }
        };
    }
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(
    client: &mut ControlClient,
    terminal: &mut impl Terminal,
) -> Result<Outcome, ClientError> {
    if !terminal.is_interactive() {
        return Ok(Outcome::refused(
            "linking shows a secret code, so it runs only on a terminal.",
            "Run it directly, without pipes or redirection.",
        ));
    }
    client.set_answer_time_limit(LINK_CLIENT_TIME_LIMIT)?;
    follow(client, terminal).unwrap_or_else(|Unwritable| {
        Ok(Outcome::Refused(
            "The terminal cannot be written, so linking was given up.\n".to_owned(),
        ))
    })
}
