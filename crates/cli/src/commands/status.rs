use std::fmt::{Display, Write};
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::time::{Duration, SystemTime};

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Request, parse};
use sig_comm_contract::notification::Connection;
use sig_comm_contract::status::{Facts, QueueUse, StatusReport, Totals};
use sig_comm_core::calendar;
use sig_comm_core::limits::CONTROL_LINE_BYTES;
use sig_comm_core::safe_text::printable;

use crate::commands::Outcome;

/// Longer than the daemon takes to answer.
pub const ANSWER_TIME_LIMIT: Duration = Duration::from_secs(10);

/// Asks the administrator's socket, which answers where the status socket is not open.
///
/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn ask(client: &mut ControlClient) -> Result<Outcome, ClientError> {
    let answer = client.request(&Request::Status {})?;
    Ok(Outcome::of(answer, StatusReport::from_result, |report| {
        describe(&report)
    }))
}

/// Reads the one answer the status socket gives whoever may ask, waiting `within` at most, which
/// must be more than nothing. Nothing is sent.
///
/// # Errors
/// Fails when the daemon gives no usable answer.
pub fn run(stream: UnixStream, within: Duration) -> Result<Outcome, ClientError> {
    // Fails once the daemon has hung up, and then no read can block.
    let _closed_already = stream.set_read_timeout(Some(within));
    let mut answer = Vec::new();
    let limit = u64::try_from(CONTROL_LINE_BYTES).unwrap_or(u64::MAX);
    stream
        .take(limit)
        .read_to_end(&mut answer)
        .map_err(|_cause| ClientError::BadAnswer)?;
    let line = answer.strip_suffix(b"\n").ok_or(ClientError::BadAnswer)?;
    let answer: Answer = parse(line).map_err(|_malformed| ClientError::BadAnswer)?;
    let Answer::Ok { result } = answer else {
        return Ok(Outcome::NoUsableAnswer);
    };
    Ok(
        StatusReport::from_result(result).map_or(Outcome::NoUsableAnswer, |report| {
            Outcome::Completed(describe(&report))
        }),
    )
}

fn describe(report: &StatusReport) -> String {
    let headline = if report.ready {
        "sig-comm is ready."
    } else {
        "sig-comm is not ready to send or receive messages."
    };
    let mut text = format!("{headline}\n");
    for problem in &report.blocked {
        let reason = printable(&problem.reason);
        let next_step = printable(&problem.next_step);
        // Writing to a string cannot fail.
        let _written = writeln!(text, "- {reason}\n  Next: {next_step}");
    }
    if !report.facts.daemon_version.is_empty() {
        if !report.blocked.is_empty() {
            // The next step must not run into the details.
            text.push('\n');
        }
        describe_facts(&mut text, &report.facts);
    }
    for warning in &report.warnings {
        fact(&mut text, "Warning", printable(warning));
    }
    text
}

fn describe_facts(text: &mut String, facts: &Facts) {
    let connection = facts.connection.map(|connection| match connection {
        Connection::Connected => "connected",
        Connection::Connecting => "connecting",
        Connection::Waiting => "waiting",
        Connection::Blocked => "not connected",
    });
    fact(text, "Connection", known(connection));
    fact(
        text,
        "Since",
        known(facts.connection_since_ms.and_then(moment)),
    );
    fact(text, "Version", printable(&facts.daemon_version));
    fact(text, "Signal library", printable(&facts.libsignal_version));
    let released = moment(facts.libsignal_released_ms)
        .and_then(|at| at.split_once(' ').map(|(date, _)| date.to_owned()));
    fact(text, "Signal library released", known(released));
    fact(text, "Started", known(facts.started_ms.and_then(moment)));
    let previous = facts.previous_exit.as_deref().map(printable);
    fact(text, "Previous run", known(previous));
    fact(
        text,
        "Restarts in the last 24 hours",
        known(facts.restarts_in_last_day),
    );
    if let Some(totals) = &facts.totals {
        describe_totals(text, totals);
    }
    for own in &facts.own {
        let heading = format!("App {}", printable(&own.app));
        describe_queue(text, &heading, own.queue.as_ref());
    }
}

fn describe_totals(text: &mut String, totals: &Totals) {
    match totals.storage {
        Some(storage) => {
            let bytes = |count: u64| format!("{count} bytes");
            fact(text, "Storage used", bytes(storage.used_bytes));
            fact(text, "Storage limit", bytes(storage.budget_bytes));
            fact(text, "Storage reserve", bytes(storage.reserve_bytes));
        }
        None => fact(text, "Storage", "unknown"),
    }
    fact(text, "Pending senders", known(totals.pending_senders));
    describe_queue(text, "All apps", totals.queue.as_ref());
    for (app, used) in &totals.apps {
        let heading = format!("App {}", printable(app));
        describe_queue(text, &heading, used.as_ref());
    }
}

fn describe_queue(text: &mut String, heading: &str, used: Option<&QueueUse>) {
    let Some(used) = used else {
        return fact(text, heading, "unknown");
    };
    let _written = writeln!(text, "{heading}:");
    fact(text, "  Waiting events", used.waiting_events);
    fact(text, "  Waiting bytes", used.waiting_bytes);
    fact(text, "  Unfinished parts", used.unfinished_parts);
    let oldest = used.oldest_age_ms.map_or_else(
        || "nothing waiting".to_owned(),
        |age| format!("{} s", Duration::from_millis(age).as_secs()),
    );
    fact(text, "  Oldest waiting", oldest);
    if used.discarded.is_empty() {
        fact(text, "  Discarded", "none");
    }
    for (reason, count) in &used.discarded {
        let name = format!("  Discarded ({})", printable(reason));
        fact(text, &name, count);
    }
    fact(text, "  Repair failures", used.recovery_failures);
    fact(text, "  Blocked chats", used.blocked_chats);
}

fn fact(text: &mut String, name: &str, value: impl Display) {
    // Writing to a string cannot fail.
    let _written = writeln!(text, "{name}: {value}");
}

fn known(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| value.to_string())
}

/// The daemon's milliseconds since 1970 as a date and a time of day.
fn moment(milliseconds: u64) -> Option<String> {
    let at = SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(milliseconds))?;
    Some(format!("{} UTC", calendar::utc(at)))
}
