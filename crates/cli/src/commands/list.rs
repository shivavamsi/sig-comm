//! The approved contacts, the approved groups, and whoever is suspended.

use std::fmt::Write as _;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_contract::trust::ContactList;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

fn contact_table(list: ContactList) -> String {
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
        let own = if contact.is_this_account {
            "  Note to Self"
        } else {
            ""
        };
        // Writing to a string cannot fail.
        let _written = writeln!(
            text,
            "{alias}  {}{own}{suspended}",
            printable(&contact.account_id)
        );
    }
    text
}

/// A suspended member who is no contact is shown here, never as a contact.
fn group_table(list: ContactList) -> String {
    let mut text = String::new();
    if list.groups.is_empty() {
        text.push_str("No groups are trusted.\n");
    }
    for group in list.groups {
        let alias = printable(&group.alias);
        let state = if group.has_left {
            format!("  left: run `sudo sig-comm untrust {alias}`")
        } else if group.is_paused {
            format!("  paused: run `sudo sig-comm confirm-group {alias}`")
        } else {
            String::new()
        };
        let _written = writeln!(
            text,
            "{alias}  group {}  {} members{state}",
            printable(&group.group_id),
            group.member_count,
        );
    }
    for account in list.suspended_members {
        let account = printable(&account);
        let _written = writeln!(
            text,
            "{account}  suspended group member: run `sudo sig-comm verify {account}`"
        );
    }
    text
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn contacts(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    show(client, contact_table)
}

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn groups(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    show(client, group_table)
}

fn show(
    client: &mut ControlClient,
    table: fn(ContactList) -> String,
) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::List {})?;
    Ok(Outcome::of(answer, ContactList::from_value, table))
}
