//! Whether the daemon can carry messages, and if not, why and what to do about it.

use std::fmt;

use crate::settings::SettingsProblem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockReason {
    SettingsMissing,
    SettingsUnprotected,
    SettingsUnreadable,
    SettingsInvalid(SettingsProblem),
    DataUnexpectedFile,
    DataUnprotected,
    DataDamaged,
    DataNewer,
    DataBudgetTooSmall,
    DataUnavailable,
    NotLinked,
    DeviceRemoved,
    SignalVersionExpired,
    /// A changed identity was seen and the suspension could not be saved.
    DenialUnsaved,
    /// An upgrade has asked the daemon to wait.
    UpgradeHeld,
}

/// A reason without its details, which is all the log may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockCode {
    SettingsMissing,
    SettingsUnprotected,
    SettingsUnreadable,
    SettingsInvalid,
    DataUnexpectedFile,
    DataUnprotected,
    DataDamaged,
    DataNewer,
    DataBudgetTooSmall,
    DataUnavailable,
    NotLinked,
    DeviceRemoved,
    SignalVersionExpired,
    DenialUnsaved,
    UpgradeHeld,
}

impl fmt::Display for BlockCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::SettingsMissing => "settings-missing",
            Self::SettingsUnprotected => "settings-unprotected",
            Self::SettingsUnreadable => "settings-unreadable",
            Self::SettingsInvalid => "settings-invalid",
            Self::DataUnexpectedFile => "data-unexpected-file",
            Self::DataUnprotected => "data-unprotected",
            Self::DataDamaged => "data-damaged",
            Self::DataNewer => "data-newer",
            Self::DataBudgetTooSmall => "data-budget-too-small",
            Self::DataUnavailable => "data-unavailable",
            Self::NotLinked => "not-linked",
            Self::DeviceRemoved => "device-removed",
            Self::SignalVersionExpired => "signal-version-expired",
            Self::DenialUnsaved => "denial-unsaved",
            Self::UpgradeHeld => "upgrade-held",
        })
    }
}

impl BlockReason {
    #[must_use]
    pub const fn code(&self) -> BlockCode {
        match self {
            Self::SettingsMissing => BlockCode::SettingsMissing,
            Self::SettingsUnprotected => BlockCode::SettingsUnprotected,
            Self::SettingsUnreadable => BlockCode::SettingsUnreadable,
            Self::SettingsInvalid(_) => BlockCode::SettingsInvalid,
            Self::DataUnexpectedFile => BlockCode::DataUnexpectedFile,
            Self::DataUnprotected => BlockCode::DataUnprotected,
            Self::DataDamaged => BlockCode::DataDamaged,
            Self::DataNewer => BlockCode::DataNewer,
            Self::DataBudgetTooSmall => BlockCode::DataBudgetTooSmall,
            Self::DataUnavailable => BlockCode::DataUnavailable,
            Self::NotLinked => BlockCode::NotLinked,
            Self::DeviceRemoved => BlockCode::DeviceRemoved,
            Self::SignalVersionExpired => BlockCode::SignalVersionExpired,
            Self::DenialUnsaved => BlockCode::DenialUnsaved,
            Self::UpgradeHeld => BlockCode::UpgradeHeld,
        }
    }

    /// The name under which apps are warned of it.
    #[must_use]
    pub const fn warning_name(&self) -> &'static str {
        match self {
            Self::SettingsMissing
            | Self::SettingsUnprotected
            | Self::SettingsUnreadable
            | Self::SettingsInvalid(_) => "settings_invalid",
            Self::DataUnexpectedFile
            | Self::DataUnprotected
            | Self::DataDamaged
            | Self::DataNewer
            | Self::DataBudgetTooSmall
            | Self::DataUnavailable => "data_unavailable",
            Self::NotLinked => "not_linked",
            Self::DeviceRemoved => "unlinked_by_phone",
            Self::SignalVersionExpired => "app_expired",
            Self::DenialUnsaved => "denial_unsaved",
            Self::UpgradeHeld => crate::upgrade::HELD,
        }
    }

    #[must_use]
    pub fn description(&self) -> String {
        let text = match self {
            Self::SettingsInvalid(problem) => {
                return format!("The settings are refused: {problem}.");
            }
            Self::SettingsMissing => "There is no settings file.",
            Self::SettingsUnprotected => "The settings file is not protected from other users.",
            Self::SettingsUnreadable => "The settings file cannot be read.",
            Self::DataUnexpectedFile => "The data folder holds an unexpected file or a link.",
            Self::DataUnprotected => "The data folder or a file in it is open to other users.",
            Self::DataDamaged => "The stored data is damaged or is not sig-comm data.",
            Self::DataNewer => "The stored data was written by a newer version.",
            Self::DataBudgetTooSmall => {
                "The data budget is smaller than the data in use and its reserve."
            }
            Self::DataUnavailable => "The data folder cannot be used.",
            Self::NotLinked => "This Mac is not linked to a Signal account.",
            Self::DeviceRemoved => "The phone removed this device from the Signal account.",
            Self::SignalVersionExpired => "Signal no longer accepts this version of sig-comm.",
            Self::DenialUnsaved => {
                "A contact's changed identity cannot be saved, so no messages are handled."
            }
            Self::UpgradeHeld => "An upgrade is in progress, so no messages are handled.",
        };
        text.to_owned()
    }

    #[must_use]
    pub const fn next_step(&self) -> &'static str {
        match self {
            Self::SettingsMissing => {
                "Create settings.toml as root with mode 0640, then run `sudo sig-comm reload`."
            }
            Self::SettingsUnprotected => {
                "Make settings.toml owned by root with mode 0640, keep its folders writable by root \
                 only, then run `sudo sig-comm reload`."
            }
            Self::SettingsUnreadable => {
                "Check the file and the disk, then run `sudo sig-comm reload`."
            }
            Self::SettingsInvalid(_) => "Correct settings.toml, then run `sudo sig-comm reload`.",
            Self::DataUnexpectedFile => {
                "Move the unexpected file out of the data folder, then run `sudo sig-comm reload`."
            }
            Self::DataUnprotected => {
                "Restore the service account as owner, with 0700 folders and 0600 files, then run `sudo sig-comm reload`."
            }
            Self::DataDamaged => {
                "Keep the data folder and restore a good copy. sig-comm will not overwrite it."
            }
            Self::DataNewer => {
                "Install the version of sig-comm that wrote the data, or a later one."
            }
            Self::DataBudgetTooSmall => "Raise data_budget_mb, then run `sudo sig-comm reload`.",
            Self::DataUnavailable => {
                "Check the data folder and the disk, then run `sudo sig-comm reload`."
            }
            Self::NotLinked => {
                "Run `sudo sig-comm link`, then scan the code in Signal on your phone: Settings > \
                 Linked devices."
            }
            Self::DeviceRemoved => "Link it again with `sudo sig-comm link`.",
            Self::SignalVersionExpired => "Upgrade sig-comm, then restart the daemon.",
            Self::DenialUnsaved => {
                "Check the data folder, the disk and data_budget_mb, then run `sudo sig-comm reload`."
            }
            Self::UpgradeHeld => "Finish it with `sudo sig-comm upgrade --recover`.",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Readiness {
    reasons: Vec<BlockReason>,
}

impl FromIterator<BlockReason> for Readiness {
    fn from_iter<Reasons: IntoIterator<Item = BlockReason>>(reasons: Reasons) -> Self {
        Self {
            reasons: reasons.into_iter().collect(),
        }
    }
}

impl Readiness {
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        self.reasons.is_empty()
    }

    #[must_use]
    pub fn reasons(&self) -> &[BlockReason] {
        &self.reasons
    }
}
