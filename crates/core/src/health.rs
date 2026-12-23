//! What the daemon knows about the computer it runs on, and what it warns about.

use std::time::Duration;

pub const DISK_ENCRYPTION_CHECK_INTERVAL: Duration = Duration::from_hours(24);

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
}

impl Warning {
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
                "Signal asks for a verification before it takes more messages, so sending is held."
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
}

impl Warnings {
    pub const fn record_disk_encryption(&mut self, state: DiskEncryption) {
        self.disk_encryption = match state {
            DiskEncryption::On => None,
            DiskEncryption::Off => Some(Warning::DiskEncryptionOff),
            DiskEncryption::Unknown => Some(Warning::DiskEncryptionUnknown),
        };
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

    pub fn active(&self) -> impl Iterator<Item = Warning> {
        self.disk_encryption
            .into_iter()
            .chain(self.logs)
            .chain(self.clock)
            .chain(self.receiving)
    }
}
