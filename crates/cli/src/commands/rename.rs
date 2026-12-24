//! Giving a contact another name.

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::Request;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(
    client: &mut ControlClient,
    alias: &str,
    new_alias: &str,
) -> Result<Outcome, ClientError> {
    let request = Request::Rename {
        alias: alias.to_owned(),
        new_alias: new_alias.to_owned(),
    };
    let answer = client.request(&request)?;
    let done = format!(
        "{} is now {}. Apps and scripts have to use the new name.\n\
         If the settings file has the old name, remove it there and run `sudo sig-comm reload`.\n",
        printable(alias),
        printable(new_alias)
    );
    Ok(Outcome::of(answer, |_nothing| Ok(()), |()| done))
}
