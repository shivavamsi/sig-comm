//! What the daemon knows about the computer it runs on, and what it warns about.

use std::time::{Duration, SystemTime};

pub const DISK_ENCRYPTION_CHECK_INTERVAL: Duration = Duration::from_hours(24);
/// How long the computer is awake without a connection before that is warned about.
pub const OUTAGE_WARNING_AFTER: Duration = Duration::from_mins(5);
/// How old a pinned release of Signal's library is before a newer one should be looked at.
pub const RELEASE_AGE_WARNING: Duration = Duration::from_hours(30 * 24);

/// Whether a connection lost when `awake` read `lost_at` has been gone long enough to warn of.
#[must_use]
pub fn is_long_disconnected(lost_at: Duration, awake: Duration) -> bool {
    awake.saturating_sub(lost_at) >= OUTAGE_WARNING_AFTER
}

#[must_use]
pub fn is_release_old(published: SystemTime, now: SystemTime) -> bool {
    now.duration_since(published)
        .is_ok_and(|age| age > RELEASE_AGE_WARNING)
}

/// Whether four fifths of the `room` for new work are in use.
#[must_use]
pub const fn is_storage_nearly_full(used: u64, room: u64) -> bool {
    used.saturating_mul(5) >= room.saturating_mul(4)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskEncryption {
    On,
    Off,
    Unknown,
}

/// A condition the administrator should fix, which does not stop messaging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    DiskEncryptionOff,
    DiskEncryptionUnknown,
    LogsUnavailable,
    ClockUncertain,
    KeyUpkeepOverdue,
    ReceivingPaused,
    SendingChallenged,
    AppQueueFull,
    AppAccessUnavailable,
    Disconnected,
    ReleaseOld,
    StorageNearlyFull,
}

impl Warning {
    /// The short name by which apps and status know it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::DiskEncryptionOff => "disk_encryption_off",
            Self::DiskEncryptionUnknown => "disk_encryption_unknown",
            Self::LogsUnavailable => "logs_unavailable",
            Self::ClockUncertain => "clock_uncertain",
            Self::KeyUpkeepOverdue => "maintenance_overdue",
            Self::ReceivingPaused => "shared_interruption",
            Self::SendingChallenged => "challenge_required",
            Self::AppQueueFull => "incoming_paused",
            Self::AppAccessUnavailable => "app_access_unavailable",
            Self::Disconnected => "disconnected_5_minutes",
            Self::ReleaseOld => "libsignal_over_30_days",
            Self::StorageNearlyFull => "storage_nearly_full",
        }
    }

    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::DiskEncryptionOff => {
                "Disk encryption is off. Turn it on to protect stored messages."
            }
            Self::DiskEncryptionUnknown => "Whether disk encryption is on cannot be determined.",
            Self::LogsUnavailable => "The log cannot be written. Check the logs folder.",
            Self::ClockUncertain => {
                "The computer's clock may be wrong. Work that depends on the time waits until Signal \
                 confirms it."
            }
            Self::KeyUpkeepOverdue => {
                "Keys have not been renewed for two weeks, so new conversations may fail. Check that \
                 sig-comm can reach Signal."
            }
            Self::ReceivingPaused => {
                "Receiving is paused for all apps: too many messages wait for room. Check the data \
                 budget and that apps take their messages."
            }
            Self::SendingChallenged => {
                "Signal asks for a verification before it takes more messages, so sending is held. \
                 Once you have done what Signal asks, run sudo sig-comm reload to allow one attempt."
            }
            Self::AppQueueFull => {
                "An app's share of the waiting messages is full, so new messages for it wait at \
                 Signal. Check that it takes its messages."
            }
            Self::AppAccessUnavailable => {
                "Apps cannot be let into the run folder, so they cannot connect. Check the run folder."
            }
            Self::Disconnected => {
                "There has been no connection to Signal for five minutes. Check the network."
            }
            Self::ReleaseOld => {
                "The pinned release of Signal's library is more than 30 days old. Review a newer \
                 release."
            }
            Self::StorageNearlyFull => {
                "Stored data takes four fifths of the room for new work. Read the waiting messages \
                 or raise the data budget."
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct Warnings {
    disk_encryption: Option<Warning>,
    logs: Option<Warning>,
    clock: Option<Warning>,
    receiving: Option<Warning>,
    app_queue: Option<Warning>,
    app_access: Option<Warning>,
    release_published: Option<SystemTime>,
}

impl Warnings {
    pub const fn record_disk_encryption(&mut self, state: DiskEncryption) {
        self.disk_encryption = match state {
            DiskEncryption::On => None,
            DiskEncryption::Off => Some(Warning::DiskEncryptionOff),
            DiskEncryption::Unknown => Some(Warning::DiskEncryptionUnknown),
        };
    }

    /// When the release of Signal's library that this build is pinned to was published.
    pub const fn record_release(&mut self, published: SystemTime) {
        self.release_published = Some(published);
    }

    #[must_use]
    pub fn release_warning(&self, now: SystemTime) -> Option<Warning> {
        self.release_published
            .filter(|&published| is_release_old(published, now))
            .map(|_| Warning::ReleaseOld)
    }

    pub const fn record_logs_unavailable(&mut self) {
        self.logs = Some(Warning::LogsUnavailable);
    }

    pub const fn record_clock(&mut self, is_certain: bool) {
        self.clock = if is_certain {
            None
        } else {
            Some(Warning::ClockUncertain)
        };
    }

    pub const fn record_receiving_paused(&mut self, is_paused: bool) {
        self.receiving = if is_paused {
            Some(Warning::ReceivingPaused)
        } else {
            None
        };
    }

    pub const fn record_app_queue_full(&mut self, is_full: bool) {
        self.app_queue = if is_full {
            Some(Warning::AppQueueFull)
        } else {
            None
        };
    }

    pub const fn record_app_access(&mut self, is_possible: bool) {
        self.app_access = if is_possible {
            None
        } else {
            Some(Warning::AppAccessUnavailable)
        };
    }

    pub fn active(&self) -> impl Iterator<Item = Warning> {
        self.disk_encryption
            .into_iter()
            .chain(self.logs)
            .chain(self.clock)
            .chain(self.receiving)
            .chain(self.app_queue)
            .chain(self.app_access)
    }
}
