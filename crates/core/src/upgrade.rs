//! Which upgrades may start, and how one that stopped is finished or undone.

use std::fmt;

/// The reason a daemon gives while it waits to be allowed traffic.
pub const HELD: &str = "upgrade_held";
/// What can be wrong with a sound daemon whose data holds no account.
const NO_ACCOUNT: [&str; 2] = ["not_linked", "unlinked_by_phone"];
/// The layouts of this build: the one it writes and the oldest it takes over.
pub const DATA_LAYOUTS: Layouts = Layouts {
    writes: 1,
    reads_from: 1,
};

/// How far an upgrade got. Saved before the step that follows is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Prepared,
    Stopped,
    Installed,
    Held,
    TrafficAllowed,
    Finished,
    /// The old programs and data are back, and the old version may run again.
    Returned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// Nothing was changed. Throw the copies away.
    Discard,
    /// The service was stopped. Start the old one.
    StartOld,
    /// Put the old programs and data back.
    Restore,
    /// The new version may have met the network. There is no way back.
    Forward,
    /// The return is made. Only the start of the old version and the clearing remain.
    Resume,
}

impl Stage {
    #[must_use]
    pub const fn recovery(self) -> Recovery {
        match self {
            Self::Prepared => Recovery::Discard,
            Self::Stopped => Recovery::StartOld,
            Self::Installed | Self::Held => Recovery::Restore,
            Self::TrafficAllowed | Self::Finished => Recovery::Forward,
            Self::Returned => Recovery::Resume,
        }
    }
}

/// The data layouts a version works with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layouts {
    pub writes: i64,
    /// The oldest layout it can take over.
    pub reads_from: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpgradeRefusal {
    NotNewer,
    BadVersion,
    CannotReadData,
}

impl fmt::Display for UpgradeRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotNewer => "The version offered is not newer than the installed one.",
            Self::BadVersion => "A version number is not of the form 1.2.3.",
            Self::CannotReadData => "The version offered cannot read the stored data.",
        })
    }
}

/// # Errors
/// Refuses a version that is not newer, or that cannot read the data as it is.
pub fn check_upgrade(
    installed: &str,
    offered: &str,
    data_layout: i64,
    offered_layouts: Layouts,
) -> Result<(), UpgradeRefusal> {
    let numbers = |version| version_numbers(version).ok_or(UpgradeRefusal::BadVersion);
    if numbers(offered)? <= numbers(installed)? {
        return Err(UpgradeRefusal::NotNewer);
    }
    let readable = offered_layouts.reads_from..=offered_layouts.writes;
    if readable.contains(&data_layout) {
        Ok(())
    } else {
        Err(UpgradeRefusal::CannotReadData)
    }
}

/// Whether a held daemon is as ready as the one it replaces: nothing may be wrong with it that
/// was not wrong before. `before` is nothing when the old daemon could not be asked.
#[must_use]
pub fn is_ready_after(before: Option<&[String]>, after: &[String]) -> bool {
    let was_wrong = |reason: &str| match before {
        Some(before) => before.iter().any(|known| known == reason),
        None => NO_ACCOUNT.contains(&reason),
    };
    after.iter().any(|reason| reason == HELD)
        && after
            .iter()
            .all(|reason| reason == HELD || was_wrong(reason))
}

fn version_numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}
