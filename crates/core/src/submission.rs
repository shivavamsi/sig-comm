//! What is handed to Signal in one submission: the same message, encrypted for each device of one
//! account.

use std::fmt;
use std::time::Duration;

use crate::account::DeviceId;
use crate::link::AccountId;

/// The form a message goes to a device in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageKind {
    /// Encrypted, and carrying what the receiver needs to set up the session.
    FirstInSession,
    /// Encrypted in a session the receiver has.
    InSession,
    /// Not encrypted, which only a request to send again is.
    Unencrypted,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DeviceMessage {
    pub device: DeviceId,
    /// Tells Signal which registration of the device the session was made with.
    pub registration_id: u32,
    pub kind: MessageKind,
    pub content: Vec<u8>,
}

/// The content is never shown, not even encrypted.
impl fmt::Debug for DeviceMessage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DeviceMessage")
            .field("device", &self.device)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    pub destination: AccountId,
    /// The time the message carries, which every device of the recipient knows it by.
    pub sent_milliseconds: u64,
    pub messages: Vec<DeviceMessage>,
}

/// Why the keys of an account's devices cannot be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceLookupFailure {
    NoSuchAccount,
    WaitRequested(Duration),
    /// No answer, or one that cannot be read.
    Unavailable,
}
