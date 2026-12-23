use std::fmt::Write;

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let request = Request::Status {};
    Ok(match client.request(&request)? {
        Answer::Ok { result } => StatusReport::from_result(result)
            .map_or(Outcome::NoUsableAnswer, |report| {
                Outcome::Completed(describe(&report))
            }),
        Answer::Refused { reason, next_step } => Outcome::refused(&reason, &next_step),
        Answer::Confirm { .. } | Answer::Show { .. } => Outcome::NoUsableAnswer,
    })
}

fn describe(report: &StatusReport) -> String {
    let state = if report.ready { "ready" } else { "blocked" };
    let mut text = format!("sig-comm is {state}.\n");
    for problem in &report.blocked {
        let reason = printable(&problem.reason);
        let next_step = printable(&problem.next_step);
        // Writing to a string cannot fail.
        let _written = writeln!(text, "- {reason}\n  Next: {next_step}");
    }
    for warning in &report.warnings {
        let _written = writeln!(text, "Warning: {}", printable(warning));
    }
    text
}
