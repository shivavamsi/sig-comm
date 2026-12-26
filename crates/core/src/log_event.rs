//! Everything sig-comm may write to its log. No event can carry text, an identity or content.

use std::fmt;
use std::time::Duration;

use crate::health::DiskEncryption;
use crate::readiness::BlockCode;
use crate::signal_service::RequestFailure;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogEvent {
    Started,
    Stopping,
    DiskEncryptionChecked(DiskEncryption),
    Blocked(BlockCode),
    Reloaded,
    ReloadRefused(BlockCode),
    Connected,
    Disconnected(Duration),
    ConnectFailed(Duration),
    ConnectDelayed(Duration),
    ClockDoubted,
    ClockTrusted,
    StopForced,
    /// A thread stopped moving, and the watchdog ends the daemon.
    Stalled,
    LinkStarted,
    Linked,
    DeviceRemoved,
    ContactApproved,
    ContactRemoved,
    ContactRenamed,
    ContactSuspended,
    ContactVerified,
    GroupApproved,
    GroupRemoved,
    /// The account is no member of an approved group any more, or the group has ended.
    GroupLeft,
    KeysUploaded,
    KeyRequestFailed(RequestFailure),
    /// The new keys, or how far the upkeep has come, could not be saved.
    KeyUpkeepNotSaved,
    /// Messages wait for room until no more can be taken in.
    ReceivingPaused,
    ReceivingResumed,
    /// Taking in a message failed through a defect of sig-comm, and the message was discarded.
    MessageFault,
    /// Signal asked for a wait before it takes more messages.
    SendDelayed(Duration),
    SendChallenged,
    /// How far a send has come could not be read or saved.
    SendNotSaved,
    /// What a change of apps leaves behind could not be cleared, and is at the next one.
    ClearingPostponed,
    /// A sent message did not reach our other devices.
    SyncFailed,
    /// A message from a contact could not be read, and the contact is asked to send it again.
    ResendRequested,
    /// A message from a contact could not be read, and they have been asked often enough today.
    RepairUsedUp,
    /// Callers have been turned away this many times since the start.
    ConnectionRefused(u64),
}

impl LogEvent {
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self {
            Self::DiskEncryptionChecked(DiskEncryption::Off | DiskEncryption::Unknown)
            | Self::Blocked(_)
            | Self::ReloadRefused(_)
            | Self::ConnectFailed(_)
            | Self::ConnectDelayed(_)
            | Self::ClockDoubted
            | Self::StopForced
            | Self::Stalled
            | Self::DeviceRemoved
            | Self::ContactSuspended
            | Self::GroupLeft
            | Self::KeyRequestFailed(_)
            | Self::KeyUpkeepNotSaved
            | Self::ReceivingPaused
            | Self::MessageFault
            | Self::SendDelayed(_)
            | Self::SendChallenged
            | Self::SendNotSaved
            | Self::ClearingPostponed
            | Self::SyncFailed
            | Self::ResendRequested
            | Self::RepairUsedUp
            | Self::ConnectionRefused(_) => Severity::Warning,
            Self::Started
            | Self::Stopping
            | Self::Reloaded
            | Self::Connected
            | Self::Disconnected(_)
            | Self::ClockTrusted
            | Self::LinkStarted
            | Self::Linked
            | Self::ContactApproved
            | Self::ContactRemoved
            | Self::ContactRenamed
            | Self::ContactVerified
            | Self::GroupApproved
            | Self::GroupRemoved
            | Self::KeysUploaded
            | Self::ReceivingResumed
            | Self::DiskEncryptionChecked(DiskEncryption::On) => Severity::Info,
        }
    }
}

impl fmt::Display for LogEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Blocked(code) => return write!(formatter, "blocked cause={code}"),
            Self::ReloadRefused(code) => return write!(formatter, "reload-refused cause={code}"),
            Self::Disconnected(after) => {
                return write!(formatter, "disconnected after_seconds={}", after.as_secs());
            }
            Self::ConnectFailed(wait) => {
                return write!(
                    formatter,
                    "connect-failed retry_in_seconds={}",
                    wait.as_secs()
                );
            }
            Self::ConnectDelayed(length) => {
                return write!(formatter, "connect-delayed by_seconds={}", length.as_secs());
            }
            Self::KeyRequestFailed(RequestFailure::Unreachable) => {
                "key-request-failed cause=unreachable"
            }
            Self::KeyRequestFailed(RequestFailure::DelayRequested(_)) => {
                "key-request-failed cause=delay-requested"
            }
            Self::KeyRequestFailed(RequestFailure::Refused) => "key-request-failed cause=refused",
            Self::KeyRequestFailed(RequestFailure::BadAnswer) => {
                "key-request-failed cause=unreadable-answer"
            }
            Self::KeysUploaded => "keys-uploaded",
            Self::KeyUpkeepNotSaved => "key-upkeep-failed cause=data",
            Self::ReceivingPaused => "receiving-paused",
            Self::ReceivingResumed => "receiving-resumed",
            Self::MessageFault => "message-fault",
            Self::ConnectionRefused(count) => {
                return write!(formatter, "connection-refused count={count}");
            }
            Self::SendDelayed(length) => {
                return write!(formatter, "send-delayed by_seconds={}", length.as_secs());
            }
            Self::SendChallenged => "send-held cause=verification-required",
            Self::SendNotSaved => "send-failed cause=data",
            Self::ClearingPostponed => "clearing-postponed cause=data",
            Self::SyncFailed => "sync-failed",
            Self::ResendRequested => "message-unreadable repair=asked",
            Self::RepairUsedUp => "message-unreadable repair=limit-reached",
            Self::Connected => "connected",
            Self::ClockDoubted => "clock state=uncertain",
            Self::ClockTrusted => "clock state=certain",
            Self::StopForced => "stop-forced",
            Self::Stalled => "stalled",
            Self::LinkStarted => "linking-started",
            Self::Linked => "linked",
            Self::ContactApproved => "contact-approved",
            Self::ContactRemoved => "contact-removed",
            Self::ContactRenamed => "contact-renamed",
            Self::ContactSuspended => "contact-suspended",
            Self::ContactVerified => "contact-verified",
            Self::GroupApproved => "group-approved",
            Self::GroupRemoved => "group-removed",
            Self::GroupLeft => "group-left",
            Self::DeviceRemoved => "blocked cause=device-removed",
            Self::Reloaded => "settings-reloaded",
            Self::Started => "started",
            Self::Stopping => "stopping",
            Self::DiskEncryptionChecked(DiskEncryption::On) => "disk-encryption state=on",
            Self::DiskEncryptionChecked(DiskEncryption::Off) => "disk-encryption state=off",
            Self::DiskEncryptionChecked(DiskEncryption::Unknown) => "disk-encryption state=unknown",
        })
    }
}
