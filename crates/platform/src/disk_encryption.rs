use std::path::Path;
use std::time::Duration;

use sig_comm_core::health::DiskEncryption;

use crate::command::answer_of;

/// Part of macOS. On a system without it the answer is unknown.
pub const STATUS_COMMAND: &str = "/usr/bin/fdesetup";
pub const CHECK_TIME_LIMIT: Duration = Duration::from_secs(5);

/// Runs `command status`, and gives up after `time_limit`. Nothing the command prints leaves this
/// function.
#[must_use]
pub fn check(command: &Path, time_limit: Duration) -> DiskEncryption {
    answer_of(command, &["status"], time_limit)
        .map_or(DiskEncryption::Unknown, |text| interpret(&text))
}

fn interpret(answer: &str) -> DiskEncryption {
    if answer.contains("in progress") {
        return DiskEncryption::Unknown;
    }
    match answer.lines().next() {
        Some("FileVault is On.") => DiskEncryption::On,
        Some("FileVault is Off.") => DiskEncryption::Off,
        _ => DiskEncryption::Unknown,
    }
}
