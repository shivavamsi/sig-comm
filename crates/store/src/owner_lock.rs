use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use crate::{OpenError, unopenable};

/// Held while one daemon uses the data folder. The system releases it when the process ends.
pub(crate) struct OwnerLock {
    file: File,
}

impl Drop for OwnerLock {
    fn drop(&mut self) {
        // Closing alone is not enough while a process being started still shares the open file.
        // Failing to unlock changes nothing, because the close that follows releases it.
        let _released_on_close = self.file.unlock();
    }
}

impl OwnerLock {
    pub(crate) fn acquire(path: &Path) -> Result<Self, OpenError> {
        let file = open_lock_file(path).map_err(unopenable)?;
        match file.try_lock() {
            Ok(()) => Ok(Self { file }),
            Err(TryLockError::WouldBlock) => Err(OpenError::Locked),
            Err(TryLockError::Error(_)) => Err(OpenError::Unavailable),
        }
    }
}

fn open_lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).mode(0o600);
    match options.clone().create_new(true).open(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => options.open(path),
        outcome => outcome,
    }
}
