//! Who wrote and is not approved: account IDs, how often and how long ago, never what they wrote.

use std::fmt::Write as _;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_contract::trust::PendingList;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..86_400 => format!("{} h", seconds / 3_600),
        _ => format!("{} days", seconds / 86_400),
    }
}

fn table(list: PendingList) -> String {
    if list.pending.is_empty() {
        return "Nobody is waiting for approval.\n".to_owned();
    }
    let mut text = String::new();
    for entry in list.pending {
        let messages = if entry.count == 1 {
            "message"
        } else {
            "messages"
        };
        // Writing to a string cannot fail.
        let _written = writeln!(
            text,
            "{}  {} {messages}, last {} ago",
            printable(&entry.account_id),
            entry.count,
            ago(entry.seconds_since_seen),
        );
    }
    text.push_str("Next: sudo sig-comm trust contact <account ID> --as <name>\n");
    text
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::Pending {})?;
    Ok(Outcome::of(answer, PendingList::from_value, table))
}
