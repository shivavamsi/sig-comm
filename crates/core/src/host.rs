//! The answers only the operating system can give. Any of them may be unknown.

use std::fs::File;
use std::os::fd::BorrowedFd;
use std::path::Path;

use crate::health::DiskEncryption;

pub const ROOT_USER: u32 = 0;

/// Who is on the other end of a local connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    User(u32),
    Unknown,
}

impl Caller {
    /// Only the effective user ID 0 administers sig-comm. An administrator group is not enough.
    #[must_use]
    pub const fn is_administrator(self) -> bool {
        matches!(self, Self::User(ROOT_USER))
    }
}

/// What kind of account a user ID belongs to. Apps may only run as ordinary ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Account {
    Ordinary,
    Administrator,
    Service,
    Root,
    Missing,
    Unknown,
}

/// Why a file that only an administrator may change cannot be trusted or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtectionFault {
    Missing,
    Weak,
    Unavailable,
}

pub trait HostSystem: Send + Sync {
    fn disk_encryption(&self) -> DiskEncryption;

    fn caller(&self, connection: BorrowedFd<'_>) -> Caller;

    fn account(&self, user_id: u32) -> Account;

    /// Opens a file that only the administrator can have written.
    ///
    /// # Errors
    /// Refuses a missing file and one that anyone else could change or replace.
    fn open_protected_file(&self, path: &Path) -> Result<File, ProtectionFault>;

    /// Whether any network could carry a connection. Assumed so when the system cannot say.
    fn has_usable_network(&self) -> bool;
}
