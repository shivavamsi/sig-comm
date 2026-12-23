use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};

use crate::commands::Outcome;

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let request = Request::Reload {};
    Ok(match client.request(&request)? {
        Answer::Ok { .. } => Outcome::Completed("Settings reloaded.\n".to_owned()),
        Answer::Refused { reason, next_step } => Outcome::refused(&reason, &next_step),
        Answer::Confirm { .. } | Answer::Show { .. } => Outcome::NoUsableAnswer,
    })
}
