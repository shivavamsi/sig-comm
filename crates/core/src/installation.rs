//! What installing and removing sig-comm may do, given what is already on the computer.

use std::fmt;
use std::ops::RangeInclusive;

/// The oldest macOS sig-comm is installed on.
pub const OLDEST_MACOS: u32 = 27;
/// IDs that macOS sets aside for the accounts of services.
pub const SERVICE_IDS: RangeInclusive<u32> = 450..=499;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct System {
    pub major: u32,
    pub is_apple_silicon: bool,
}

impl System {
    #[must_use]
    pub const fn is_supported(self) -> bool {
        self.major >= OLDEST_MACOS && self.is_apple_silicon
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallState {
    Installing,
    Installed,
    Removing,
    Removed,
}

/// What an earlier run wrote down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known {
    pub state: InstallState,
    pub service_user_id: u32,
    /// Whether the programs on offer are the recorded ones.
    pub is_same_program: bool,
}

/// The user and group that have the service account's name, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundAccount {
    pub user_id: Option<u32>,
    pub group_id: Option<u32>,
}

impl FoundAccount {
    fn is_absent(self) -> bool {
        self.user_id.is_none() && self.group_id.is_none()
    }

    /// Whether whatever part is there has this ID.
    fn has_no_other_than(self, id: u32) -> bool {
        [self.user_id, self.group_id]
            .into_iter()
            .flatten()
            .all(|found| found == id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Removal {
    /// The account is there and is the one an install made.
    pub account: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallRefusal {
    UnrelatedAccount,
    Installed,
    Removing,
    NotInstalled,
}

impl fmt::Display for InstallRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnrelatedAccount => {
                "An account or group named _sigcomm exists that sig-comm did not make. Nothing was changed."
            }
            Self::Installed => {
                "Another version of sig-comm is installed. Change versions with `sudo sig-comm upgrade`."
            }
            Self::Removing => {
                "A removal was started and not finished. Finish it with `sudo sig-comm uninstall`."
            }
            Self::NotInstalled => "sig-comm is not installed.",
        })
    }
}

/// The account ID to carry on with, or none where a new one is to be chosen.
///
/// # Errors
/// Refuses what only `upgrade` or `uninstall` may do, and an account it did not make.
pub fn plan_install(
    known: Option<Known>,
    found: FoundAccount,
) -> Result<Option<u32>, InstallRefusal> {
    let Some(known) = known else {
        return found
            .is_absent()
            .then_some(None)
            .ok_or(InstallRefusal::UnrelatedAccount);
    };
    match known.state {
        InstallState::Removing => Err(InstallRefusal::Removing),
        InstallState::Removed if found.is_absent() => Ok(None),
        InstallState::Removed => Err(InstallRefusal::UnrelatedAccount),
        InstallState::Installing | InstallState::Installed => {
            if !found.has_no_other_than(known.service_user_id) {
                Err(InstallRefusal::UnrelatedAccount)
            } else if known.state == InstallState::Installed && !known.is_same_program {
                Err(InstallRefusal::Installed)
            } else {
                Ok(Some(known.service_user_id))
            }
        }
    }
}

/// # Errors
/// Refuses where nothing is installed.
pub fn plan_removal(known: Option<Known>, found: FoundAccount) -> Result<Removal, InstallRefusal> {
    match known {
        Some(known) if known.state != InstallState::Removed => Ok(Removal {
            account: !found.is_absent() && found.has_no_other_than(known.service_user_id),
        }),
        _ => Err(InstallRefusal::NotInstalled),
    }
}
