//! The linked account, as a completed link hands it over to be kept.

use std::fmt;

use crate::link::AccountId;

/// Which of an account's devices this daemon is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId(u8);

const LARGEST_DEVICE_ID: u8 = 127;

impl DeviceId {
    #[must_use]
    pub const fn new(number: u8) -> Option<Self> {
        if number == 0 || number > LARGEST_DEVICE_ID {
            None
        } else {
            Some(Self(number))
        }
    }

    #[must_use]
    pub const fn number(self) -> u8 {
        self.0
    }
}

/// What a linked device presents to Signal.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub account: AccountId,
    pub device: DeviceId,
    pub password: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credentials(..)")
    }
}

/// What a protocol record is. The content belongs to Signal's library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKind {
    AccountIdentity,
    PhoneIdentity,
    AccountRegistrationId,
    PhoneRegistrationId,
    AccountSignedPreKey,
    PhoneSignedPreKey,
    AccountLastResortKey,
    PhoneLastResortKey,
    AccountOneTimeKey,
    PhoneOneTimeKey,
    AccountOneTimePostQuantumKey,
    PhoneOneTimePostQuantumKey,
    AccountSession,
    PhoneSession,
    AccountUpkeep,
    PhoneUpkeep,
    RepairHistory,
    AccountSeenBaseKeys,
    PhoneSeenBaseKeys,
    WritesToPhoneNumber,
    SenderKey,
}

impl RecordKind {
    /// The number that marks the kind in stored data, so it never changes.
    #[must_use]
    pub const fn stored_code(self) -> u8 {
        match self {
            Self::AccountIdentity => 1,
            Self::PhoneIdentity => 2,
            Self::AccountRegistrationId => 3,
            Self::PhoneRegistrationId => 4,
            Self::AccountSignedPreKey => 5,
            Self::PhoneSignedPreKey => 6,
            Self::AccountLastResortKey => 7,
            Self::PhoneLastResortKey => 8,
            Self::AccountOneTimeKey => 9,
            Self::PhoneOneTimeKey => 10,
            Self::AccountOneTimePostQuantumKey => 11,
            Self::PhoneOneTimePostQuantumKey => 12,
            Self::AccountSession => 13,
            Self::PhoneSession => 14,
            Self::AccountUpkeep => 15,
            Self::PhoneUpkeep => 16,
            Self::RepairHistory => 17,
            Self::AccountSeenBaseKeys => 18,
            Self::PhoneSeenBaseKeys => 19,
            Self::WritesToPhoneNumber => 20,
            Self::SenderKey => 21,
        }
    }
}

/// An opaque record, often a private key.
#[derive(Clone, PartialEq, Eq)]
pub struct ProtocolRecord {
    pub kind: RecordKind,
    pub id: u32,
    pub content: Vec<u8>,
}

impl fmt::Debug for ProtocolRecord {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProtocolRecord")
            .field("kind", &self.kind)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// Everything a registered device has to keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLink {
    pub credentials: Credentials,
    /// The account's second identity, which belongs to its phone number.
    pub phone_identity: AccountId,
    pub records: Vec<ProtocolRecord>,
}
