//! The approved contacts and whether any of them is suspended.

use std::fmt::Write as _;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_contract::trust::ContactList;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

fn table(list: ContactList) -> String {
    if list.contacts.is_empty() {
        return "No contacts are trusted.\n".to_owned();
    }
    let mut text = String::new();
    for contact in list.contacts {
        let alias = printable(&contact.alias);
        let suspended = if contact.is_suspended {
            format!("  suspended: run `sudo sig-comm verify {alias}`")
        } else {
            String::new()
        };
        // Writing to a string cannot fail.
        let _written = writeln!(
            text,
            "{alias}  {}{suspended}",
            printable(&contact.account_id)
        );
    }
    text
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::List {})?;
    Ok(Outcome::of(answer, ContactList::from_value, table))
}
