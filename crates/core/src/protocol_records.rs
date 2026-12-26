//! The records Signal's library keeps for a link, named so that the store can hold them without
//! knowing what they say.

use crate::account::DeviceId;
use crate::link::AccountId;

/// Which of the account's two identities: the account's own, or its phone number's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OurIdentity {
    Account,
    Phone,
}

impl OurIdentity {
    pub const ALL: [Self; 2] = [Self::Account, Self::Phone];
}

/// One device of another account, or of our own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerDevice {
    pub account: AccountId,
    pub device: DeviceId,
}

/// The keys an identity has many of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// Used once.
    OneTime,
    Signed,
    /// Post-quantum, used once.
    OneTimePostQuantum,
    /// Post-quantum, used when no one-time key is left.
    LastResort,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordKey {
    Identity(OurIdentity),
    RegistrationId(OurIdentity),
    Key(OurIdentity, KeyKind, u32),
    /// The first messages that used the last resort key with this number.
    SeenBaseKeys(OurIdentity, u32),
    Session(OurIdentity, PeerDevice),
    /// What a member of an approved group writes to it with, under its distribution ID.
    SenderKey(PeerDevice, [u8; 16]),
    /// Present while a contact writes to the phone number's identity rather than the account's.
    WritesToPhoneNumber(AccountId),
}

/// The data could not be read or changed. It says nothing about what was being processed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordsFailure;

/// The records of one link, inside one change of the stored data.
pub trait ProtocolRecords {
    /// # Errors
    /// Fails when the data cannot be read.
    fn record(&self, key: RecordKey) -> Result<Option<Vec<u8>>, RecordsFailure>;

    /// # Errors
    /// Fails when the data cannot be written.
    fn save(&mut self, key: RecordKey, content: &[u8]) -> Result<(), RecordsFailure>;

    /// # Errors
    /// Fails when the data cannot be written.
    fn remove(&mut self, key: RecordKey) -> Result<(), RecordsFailure>;

    /// # Errors
    /// Fails when the data cannot be read.
    fn key_numbers(&self, identity: OurIdentity, kind: KeyKind)
    -> Result<Vec<u32>, RecordsFailure>;

    /// The devices of `account` there is a session with.
    ///
    /// # Errors
    /// Fails when the data cannot be read.
    fn session_devices(
        &self,
        identity: OurIdentity,
        account: AccountId,
    ) -> Result<Vec<DeviceId>, RecordsFailure>;
}
