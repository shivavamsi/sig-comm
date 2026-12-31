//! Who wrote and is not approved, and in which groups: IDs, how often and how long ago, never what
//! was written.

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_contract::trust::{PendingCheck, PendingList};
use sig_comm_core::safe_text::printable;

use crate::commands::{OWN_ACCOUNT, Outcome, grouped};

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..86_400 => format!("{} h", seconds / 3_600),
        _ => format!("{} days", seconds / 86_400),
    }
}

fn number_of(phone_number: Option<&str>) -> String {
    phone_number.map_or_else(
        || "number not shared or unavailable".to_owned(),
        |number| format!("{} (last checked message)", printable(number)),
    )
}

fn line(who: &str, count: u64, seconds_since_seen: u64) -> String {
    let messages = if count == 1 { "message" } else { "messages" };
    format!(
        "{who}  {count} {messages}, last {} ago",
        ago(seconds_since_seen)
    )
}

fn table(list: PendingList) -> String {
    if list.pending.is_empty() && list.groups.is_empty() {
        return "Nobody is waiting for approval.\n".to_owned();
    }
    let has_senders = !list.pending.is_empty();
    let has_strangers = list.pending.iter().any(|entry| !entry.is_this_account);
    let has_groups = !list.groups.is_empty();
    let mut text = String::new();
    for entry in list.pending {
        let mut who = printable(&entry.account_id);
        if entry.is_this_account {
            who.push_str("  your own account (Note to Self)");
        }
        text.push_str(&line(&who, entry.count, entry.seconds_since_seen));
        if !entry.is_this_account {
            text.push_str(", ");
            text.push_str(&number_of(entry.phone_number.as_deref()));
        }
        text.push('\n');
    }
    for entry in list.groups {
        let who = format!("group {}", printable(&entry.group_id));
        text.push_str(&line(&who, entry.count, entry.seconds_since_seen));
        text.push('\n');
    }
    if has_strangers {
        // A sender's profile key is inside their message, so a stranger's name cannot be had.
        text.push_str(
            "No names are shown, because sig-comm opens no stranger's message.\n\
             To check who one is: sudo sig-comm pending <account ID>\n",
        );
    }
    if has_senders {
        text.push_str("Next: sudo sig-comm trust contact <account ID> --as <name>\n");
    }
    if has_groups {
        text.push_str("Next: sudo sig-comm trust group <group ID> --as <name>\n");
    }
    text
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::Pending {})?;
    Ok(Outcome::of(answer, PendingList::from_value, table))
}

fn comparison(check: PendingCheck) -> String {
    let account = printable(&check.account_id);
    let Some(safety_number) = check.safety_number else {
        return format!(
            "Account ID: {account}\n{OWN_ACCOUNT}\
             Nothing was changed. To trust it: sudo sig-comm trust contact {account} --as <name>\n"
        );
    };
    let phone_number = number_of(check.phone_number.as_deref());
    format!(
        "Account ID: {account}\nNumber: {phone_number}\nSafety number:\n{}\
         Ask the person to open your chat in Signal, tap its header and choose View Safety Number.\n\
         Compare every digit in person or on a call you already trust. If any digit differs, or you \
         cannot check, do not trust this account.\n\
         Nothing was changed. If all match: sudo sig-comm trust contact {account} --as <name>\n",
        grouped(&safety_number),
    )
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn inspect(client: &mut ControlClient, account_id: &str) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::InspectPending {
        account_id: account_id.to_owned(),
    })?;
    Ok(Outcome::of(answer, PendingCheck::from_value, comparison))
}
