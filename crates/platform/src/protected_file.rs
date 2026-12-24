//! Files that only one account may write, such as the settings that only root may change. Extended
//! access lists are not examined: only an administrator can add one to these folders.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use nix::errno::Errno;
use nix::fcntl::OFlag;
use sig_comm_core::host::{ProtectionFault, ROOT_USER};

/// The owner may read and write, the group may read.
const ALLOWED_FILE_BITS: u32 = 0o640;
const OTHERS_MAY_WRITE: u32 = 0o022;
const STICKY: u32 = 0o1000;

/// Who owns a file or folder, and what its permissions allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ownership {
    pub user_id: u32,
    pub group_id: u32,
    pub mode: u32,
}

impl Ownership {
    pub(crate) fn of(metadata: &Metadata) -> Self {
        Self {
            user_id: metadata.uid(),
            group_id: metadata.gid(),
            mode: metadata.permissions().mode() & 0o7777,
        }
    }
}

#[must_use]
pub const fn is_protected_file(found: Ownership, owner: u32, group: u32) -> bool {
    found.user_id == owner && found.group_id == group && found.mode & !ALLOWED_FILE_BITS == 0
}

/// The folder holding a file must be writable by its owner only. A folder higher up may be shared
/// if it is root's and sticky, because nobody can then replace another account's entry in it.
#[must_use]
pub const fn is_protected_folder(found: Ownership, owner: u32, is_direct_parent: bool) -> bool {
    let is_roots = found.user_id == ROOT_USER;
    let is_shared = found.mode & OTHERS_MAY_WRITE != 0;
    let is_shared_safely = !is_direct_parent && is_roots && found.mode & STICKY != 0;
    (is_roots || found.user_id == owner) && (!is_shared || is_shared_safely)
}

/// Opens a file that `owner` wrote and nobody else could have written or replaced.
///
/// # Errors
/// Refuses a link, another owner or group, permissions beyond 0640, and a folder above it that
/// someone else could change.
pub fn open_protected_file(path: &Path, owner: u32, group: u32) -> Result<File, ProtectionFault> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlag::O_NOFOLLOW.bits() | OFlag::O_NONBLOCK.bits())
        .open(path)
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => ProtectionFault::Missing,
            _ if error.raw_os_error() == Some(Errno::ELOOP as i32) => ProtectionFault::Weak,
            _ => ProtectionFault::Unavailable,
        })?;
    let metadata = file.metadata().map_err(unavailable)?;
    if !metadata.is_file() || !is_protected_file(Ownership::of(&metadata), owner, group) {
        return Err(ProtectionFault::Weak);
    }
    check_folders_above(path, owner)?;
    Ok(file)
}

fn check_folders_above(path: &Path, owner: u32) -> Result<(), ProtectionFault> {
    let parent = path.parent().ok_or(ProtectionFault::Unavailable)?;
    let parent = fs::canonicalize(parent).map_err(unavailable)?;
    for (distance, folder) in parent.ancestors().enumerate() {
        let metadata = fs::symlink_metadata(folder).map_err(unavailable)?;
        if !is_protected_folder(Ownership::of(&metadata), owner, distance == 0) {
            return Err(ProtectionFault::Weak);
        }
    }
    Ok(())
}

/// The cause is dropped: callers may only learn that the file cannot be used.
fn unavailable(_cause: std::io::Error) -> ProtectionFault {
    ProtectionFault::Unavailable
}
