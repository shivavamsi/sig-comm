//! One daemon to a folder. The lock ends with the process, however it ends.

use std::fs::{File, TryLockError};
use std::path::Path;

use sig_comm_platform::private_files::open_private_file;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockError {
    Held,
    Unusable,
}

#[derive(Debug)]
pub struct InstanceLock(File);

impl InstanceLock {
    /// # Errors
    /// Refuses while another daemon holds the lock, and a lock file that others could use.
    pub fn acquire(path: &Path, owner: u32) -> Result<Self, LockError> {
        let file = open_private_file(path, owner).map_err(|_cause| LockError::Unusable)?;
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(TryLockError::WouldBlock) => Err(LockError::Held),
            Err(TryLockError::Error(_)) => Err(LockError::Unusable),
        }
    }
}

impl Drop for InstanceLock {
    /// Released explicitly: a program being started still holds a copy of the file for a moment,
    /// which would keep the lock after the daemon has let go of it.
    fn drop(&mut self) {
        let _already_released = self.0.unlock();
    }
}
