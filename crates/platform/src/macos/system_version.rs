//! Which macOS and processor this is. Anything that cannot be found out is unknown.

use std::path::Path;
use std::time::Duration;

use sig_comm_core::installation::System;

use crate::command::answer_of;

const VERSION_COMMAND: &str = "/usr/bin/sw_vers";
const PROCESSOR_COMMAND: &str = "/usr/sbin/sysctl";
const TIME_LIMIT: Duration = Duration::from_secs(10);

#[must_use]
pub fn system() -> Option<System> {
    let version = answer_of(Path::new(VERSION_COMMAND), &["-productVersion"], TIME_LIMIT)?;
    // The hardware is asked, so that a translated program is not taken for an Intel Mac. An Intel
    // Mac does not know the name at all.
    let has_arm = answer_of(
        Path::new(PROCESSOR_COMMAND),
        &["-n", "hw.optional.arm64"],
        TIME_LIMIT,
    );
    Some(System {
        major: major_version(&version)?,
        is_apple_silicon: has_arm.is_some_and(|answer| answer.trim() == "1"),
    })
}

#[must_use]
pub fn major_version(version: &str) -> Option<u32> {
    version.trim().split('.').next()?.parse().ok()
}
