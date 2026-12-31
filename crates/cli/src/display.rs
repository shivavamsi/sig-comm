//! What a person reads of one event. Nothing in it can move the cursor, hide text or pass for
//! another line of the program.

use std::process::Command;
use std::time::{Duration, SystemTime};

use sig_comm_contract::notification::{DeliveryNotice, MessageNotice, Outcome};
use sig_comm_core::calendar;
use sig_comm_core::safe_text::printable;

/// `when` is the time the sender states, if it states one.
#[must_use]
pub fn message(notice: &MessageNotice, when: Option<&str>) -> String {
    let when = when.unwrap_or("time unknown");
    let sender = if notice.is_own {
        "me"
    } else {
        match notice.sender_alias.as_deref() {
            // A contact may be called `me`, and must not read as the owner.
            Some("me") => "me (contact)",
            alias => alias.unwrap_or(&notice.sender_id),
        }
    };
    let delay = if notice.delayed { " (delayed)" } else { "" };
    line(
        &notice.chat,
        when,
        &format!("{sender}{delay}"),
        &notice.text,
    )
}

/// One text of a conversation, shown the same way whoever wrote it.
#[must_use]
pub fn line(chat: &str, when: &str, sender: &str, text: &str) -> String {
    let (chat, sender) = (printable(chat), printable(sender));
    // Later lines are indented, so that none looks like a new message.
    let text: Vec<String> = text.split('\n').map(printable).collect();
    let text = text.join("\n    ");
    format!("[{chat}] {when} {sender}: {text}")
}

/// A result is known by its send ID alone.
#[must_use]
pub fn delivery(notice: &DeliveryNotice) -> String {
    let outcome = match notice.outcome {
        Outcome::Sent => "sent",
        Outcome::Failed => "failed",
        Outcome::Unknown => "unknown",
    };
    let send = printable(&notice.send_id);
    let (confirmed, total) = (notice.confirmed_parts, notice.total_parts);
    let reason = notice
        .reason
        .as_deref()
        .map_or_else(String::new, |reason| format!(", {}", printable(reason)));
    let members = match (notice.accepted_members, notice.total_members) {
        (Some(accepted), Some(all)) => format!(", {accepted} of {all} members"),
        _ => String::new(),
    };
    let warning = if notice.outcome == Outcome::Unknown {
        ". It may have been sent. It was not repeated."
    } else {
        ""
    };
    format!("{outcome} {send} ({confirmed} of {total} parts{reason}{members}){warning}")
}

/// The date and time of day at `milliseconds` since 1970 in the computer's time zone. Only the
/// system knows the zone's rules without another library, so its `date` is asked.
#[must_use]
pub fn local_time(milliseconds: u64) -> String {
    let seconds = milliseconds / 1_000;
    let at = if cfg!(target_os = "macos") {
        ["-r".to_owned(), seconds.to_string()]
    } else {
        ["-d".to_owned(), format!("@{seconds}")]
    };
    let told = Command::new("/bin/date")
        .args(at)
        .arg("+%Y-%m-%d %H:%M:%S")
        .output();
    told.ok()
        .filter(|date| date.status.success())
        .and_then(|date| String::from_utf8(date.stdout).ok())
        .map_or_else(
            || universal_time(seconds),
            |date| date.trim_end().to_owned(),
        )
}

fn universal_time(seconds: u64) -> String {
    SystemTime::UNIX_EPOCH
        .checked_add(Duration::from_secs(seconds))
        .map_or_else(
            || "time unknown".to_owned(),
            |at| format!("{} UTC", calendar::utc(at)),
        )
}
