//! Removing a contact.

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient, alias: &str) -> Result<Outcome, ClientError> {
    let request = Request::Untrust {
        alias: alias.to_owned(),
    };
    let answer = client.request(&request)?;
    Ok(Outcome::of(answer, Ok, |_nothing| {
        format!("{} is no longer trusted.\n", printable(alias))
    }))
}
