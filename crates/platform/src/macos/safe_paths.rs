//! Places of an installation that nobody but the administrator can change or redirect.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::protected_file::{Ownership, is_protected_folder};

/// What is expected at a destination, where something is there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// A file that only the administrator may change.
    File,
    /// A folder that only the administrator may change.
    Folder,
    /// A folder that the service writes to. It is the administrator's or `service_user`'s, and
    /// nobody else's to change.
    ServiceFolder { service_user: Option<u32> },
}

/// Looks at `destination` and everything above it, from `root` down. What is not there yet is
/// fine.
///
/// # Errors
/// Names the first path that is a link, of the wrong kind or open to someone else's changes.
pub fn check_destination(
    root: &Path,
    destination: &Path,
    expected: Destination,
    administrator: u32,
) -> Result<(), PathBuf> {
    let below = destination
        .strip_prefix(root)
        .map_err(|_outside| destination.to_owned())?;
    let mut path = root.to_owned();
    let mut names = below.components();
    loop {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(path),
        };
        let found = Ownership::of(&metadata);
        let is_trusted = if path == destination {
            match expected {
                Destination::File => {
                    metadata.is_file() && is_protected_folder(found, administrator, true)
                }
                Destination::Folder => {
                    metadata.is_dir() && is_protected_folder(found, administrator, true)
                }
                Destination::ServiceFolder { service_user } => {
                    metadata.is_dir()
                        && (is_protected_folder(found, administrator, true)
                            || service_user
                                .is_some_and(|user| is_protected_folder(found, user, true)))
                }
            }
        } else {
            let is_parent = destination.parent() == Some(path.as_path());
            metadata.is_dir() && is_protected_folder(found, administrator, is_parent)
        };
        if !is_trusted {
            return Err(path);
        }
        let Some(name) = names.next() else {
            return Ok(());
        };
        path.push(name);
    }
}
