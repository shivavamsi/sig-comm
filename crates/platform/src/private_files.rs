//! Folders and files that only the daemon's account may use. Anything that differs from that is
//! refused and left as it is. Extended access lists are not examined: only an administrator can
//! add one to these folders.

use std::fmt;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, Permissions};
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

use nix::fcntl::OFlag;

const FOLDER_MODE: u32 = 0o700;
const FILE_MODE: u32 = 0o600;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateFileError {
    Link,
    NotAFolder,
    NotAFile,
    WrongOwner,
    WrongPermissions,
    UnexpectedFile,
    Unavailable,
}

impl fmt::Display for PrivateFileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Link => "a link is where a private file or folder belongs",
            Self::NotAFolder => "something else is where a private folder belongs",
            Self::NotAFile => "something else is where a private file belongs",
            Self::WrongOwner => "a private file or folder has another owner",
            Self::WrongPermissions => {
                "a private file or folder has other permissions than it needs"
            }
            Self::UnexpectedFile => "a private folder holds an unexpected file",
            Self::Unavailable => "a private file or folder cannot be used",
        })
    }
}

impl std::error::Error for PrivateFileError {}

#[must_use]
pub fn effective_user_id() -> u32 {
    nix::unistd::geteuid().as_raw()
}

#[must_use]
pub fn effective_group_id() -> u32 {
    nix::unistd::getegid().as_raw()
}

/// Creates the folder for `owner` when it is missing, and checks it when it is there.
///
/// # Errors
/// Refuses a link, another kind of file, another owner and any mode but 0700.
pub fn prepare_private_folder(folder: &Path, owner: u32) -> Result<(), PrivateFileError> {
    if is_missing(folder)? {
        if owner != effective_user_id() {
            return Err(PrivateFileError::WrongOwner);
        }
        DirBuilder::new()
            .mode(FOLDER_MODE)
            .create(folder)
            .and_then(|()| fs::set_permissions(folder, Permissions::from_mode(FOLDER_MODE)))
            .map_err(unavailable)?;
    }
    check_folder(folder, owner)
}

/// Checks a private folder and that it holds nothing but private files named in `allowed`.
///
/// # Errors
/// Refuses an unexpected name, and for the folder or any file a link, another kind of file,
/// another owner or any mode but 0700 and 0600.
pub fn verify_private_files(
    folder: &Path,
    owner: u32,
    allowed: &[impl AsRef<str>],
) -> Result<(), PrivateFileError> {
    check_folder(folder, owner)?;
    let entries = fs::read_dir(folder).map_err(unavailable)?;
    for entry in entries {
        let entry = entry.map_err(unavailable)?;
        let name = entry.file_name();
        if !allowed.iter().any(|expected| name == expected.as_ref()) {
            return Err(PrivateFileError::UnexpectedFile);
        }
        check_file(&entry.path(), owner)?;
    }
    Ok(())
}

/// Opens a private file for appending, creating it for `owner` when it is missing.
///
/// # Errors
/// Refuses a link, another kind of file, another owner and any mode but 0600.
pub fn open_private_file(path: &Path, owner: u32) -> Result<File, PrivateFileError> {
    if is_missing(path)? && owner != effective_user_id() {
        return Err(PrivateFileError::WrongOwner);
    }
    let mut options = OpenOptions::new();
    options
        .append(true)
        .mode(FILE_MODE)
        .custom_flags(OFlag::O_NOFOLLOW.bits());
    let file = match options.clone().create_new(true).open(path) {
        Ok(file) => file
            .set_permissions(Permissions::from_mode(FILE_MODE))
            .map(|()| file),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            check_file(path, owner)?;
            options.open(path)
        }
        Err(error) => Err(error),
    }
    .map_err(unavailable)?;
    let opened = file.metadata().map_err(unavailable)?;
    check_access(&opened, owner, FILE_MODE)?;
    Ok(file)
}

/// The cause is dropped: callers may only learn that the file cannot be used.
pub(crate) fn unavailable(_cause: std::io::Error) -> PrivateFileError {
    PrivateFileError::Unavailable
}

fn is_missing(path: &Path) -> Result<bool, PrivateFileError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(_) => Err(PrivateFileError::Unavailable),
    }
}

fn metadata_without_following(path: &Path) -> Result<Metadata, PrivateFileError> {
    let metadata = fs::symlink_metadata(path).map_err(unavailable)?;
    if metadata.is_symlink() {
        return Err(PrivateFileError::Link);
    }
    Ok(metadata)
}

fn check_folder(folder: &Path, owner: u32) -> Result<(), PrivateFileError> {
    let metadata = metadata_without_following(folder)?;
    if !metadata.is_dir() {
        return Err(PrivateFileError::NotAFolder);
    }
    check_access(&metadata, owner, FOLDER_MODE)
}

fn check_file(path: &Path, owner: u32) -> Result<(), PrivateFileError> {
    let metadata = metadata_without_following(path)?;
    if !metadata.is_file() {
        return Err(PrivateFileError::NotAFile);
    }
    check_access(&metadata, owner, FILE_MODE)
}

fn check_access(metadata: &Metadata, owner: u32, mode: u32) -> Result<(), PrivateFileError> {
    if metadata.uid() != owner {
        return Err(PrivateFileError::WrongOwner);
    }
    if metadata.permissions().mode() & 0o777 != mode {
        return Err(PrivateFileError::WrongPermissions);
    }
    Ok(())
}
