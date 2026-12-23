use std::time::{Duration, SystemTime};

pub const MINIMUM_RELEASE_AGE: Duration = Duration::from_hours(7 * 24);

/// A Signal release this build is pinned to, recorded in `docs/dependencies.md`.
#[derive(Debug, Clone, Copy)]
pub struct PinnedRelease {
    pub component: &'static str,
    pub version: &'static str,
    pub commit: &'static str,
    published_unix_seconds: u64,
}

impl PinnedRelease {
    #[must_use]
    pub fn published(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.published_unix_seconds)
    }
}

pub const LIBSIGNAL: PinnedRelease = PinnedRelease {
    component: "libsignal",
    version: "0.108.8",
    commit: "b248c7c0fff748b3a105cdd224e9205144996b6c",
    published_unix_seconds: 1_796_182_094,
};

pub const SIGNAL_DESKTOP: PinnedRelease = PinnedRelease {
    component: "Signal Desktop",
    version: "8.38.0",
    commit: "3a07c855faf1d584a012983462b6f7d50ac697ed",
    published_unix_seconds: 1_796_940_917,
};

#[derive(Debug, Clone, Copy)]
pub struct SecurityException<'record> {
    pub reason: &'record str,
    pub reviewer: &'record str,
    pub revisit_by: SystemTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    TooNew,
    IncompleteException,
    ExpiredException,
}

pub fn check_release_age(
    published: SystemTime,
    adopted: SystemTime,
    exception: Option<SecurityException<'_>>,
    today: SystemTime,
) -> Result<(), Refusal> {
    match exception {
        Some(exception) => check_exception(exception, today),
        None => match adopted.duration_since(published) {
            Ok(age) if age >= MINIMUM_RELEASE_AGE => Ok(()),
            _ => Err(Refusal::TooNew),
        },
    }
}

fn check_exception(exception: SecurityException<'_>, today: SystemTime) -> Result<(), Refusal> {
    if exception.reason.trim().is_empty() || exception.reviewer.trim().is_empty() {
        Err(Refusal::IncompleteException)
    } else if today >= exception.revisit_by {
        Err(Refusal::ExpiredException)
    } else {
        Ok(())
    }
}
