//! The files of an installation: made with their mode and owner, replaced whole and removed
//! without following links.

use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sig_comm_contract::installation::InstallationRecord;
use sig_comm_contract::upgrade::UpgradeRecord;
use sig_comm_core::layout::InstallPaths;
use sig_comm_core::upgrade::Stage;
use sig_comm_platform::macos::safe_paths::{Destination, check_destination};

use crate::machine::Machine;

/// The group of root's own files.
pub const WHEEL: u32 = 0;
const FOLDER_MODE: u32 = 0o755;
pub const PRIVATE_FOLDER_MODE: u32 = 0o700;
pub const PRIVATE_FILE_MODE: u32 = 0o600;
pub const PUBLIC_FILE_MODE: u32 = 0o644;
pub const PROGRAM_MODE: u32 = 0o755;
pub const SETTINGS_MODE: u32 = 0o640;
pub const DAEMON_PROGRAM: &str = "sig-commd";
pub const COMMAND_PROGRAM: &str = "sig-comm";
/// Added to a file's name while it is written.
const PARTIAL: &str = ".installing";

/// Every place installing and upgrading write to, with what may be there already.
pub fn destinations(
    paths: &InstallPaths,
    service_user: Option<u32>,
) -> [(PathBuf, Destination); 13] {
    let layout = paths.layout();
    let daemon = paths.daemon();
    let bin = daemon.parent().unwrap_or(&daemon).to_owned();
    let service = Destination::ServiceFolder { service_user };
    [
        (paths.command(), Destination::File),
        (paths.start_settings(), Destination::File),
        (bin, Destination::Folder),
        (paths.daemon(), Destination::File),
        (layout.settings_file(), Destination::File),
        (paths.record(), Destination::File),
        (layout.data_folder(), service),
        (layout.logs_folder(), service),
        (layout.run_folder(), service),
        (layout.hold_marker(), Destination::File),
        (paths.upgrade_folder(), Destination::Folder),
        (paths.recovery_settings(), Destination::File),
        (paths.lock_file(), Destination::File),
    ]
}

/// The first place that someone else could change or has redirected.
pub fn unsafe_destination(paths: &InstallPaths, administrator: u32) -> Option<PathBuf> {
    // A record that cannot be read names nobody, and the caller says that it is damaged.
    let service_user = read_record(paths)
        .ok()
        .flatten()
        .map(|record| record.service_user_id);
    destinations(paths, service_user)
        .into_iter()
        .find_map(|(destination, expected)| {
            check_destination(paths.root(), &destination, expected, administrator).err()
        })
}

/// The installation, held until the file is dropped, so that one command at a time changes it.
/// The file is root's alone: an account that could open it could hold the lock against root.
///
/// # Errors
/// Fails at once while another command holds it.
pub fn lock(paths: &InstallPaths) -> io::Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(PRIVATE_FILE_MODE)
        .open(paths.lock_file())?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(io::Error::other(
            "another install, upgrade or removal is running",
        )),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Creates a folder that others use too, where it is missing. One that is there stays as it is.
pub fn ensure_shared_folder(folder: &Path) -> io::Result<()> {
    let missing: Vec<&Path> = folder
        .ancestors()
        .take_while(|path| !path.exists())
        .collect();
    for path in missing.into_iter().rev() {
        DirBuilder::new().mode(FOLDER_MODE).create(path)?;
        // The mode asked for above is narrowed by the caller's umask.
        fs::set_permissions(path, Permissions::from_mode(FOLDER_MODE))?;
    }
    Ok(())
}

/// Creates one of sig-comm's own folders and sets its mode and owner.
pub fn ensure_folder(
    machine: &impl Machine,
    folder: &Path,
    mode: u32,
    user: u32,
    group: u32,
) -> io::Result<()> {
    ensure_shared_folder(folder)?;
    fs::set_permissions(folder, Permissions::from_mode(mode))?;
    machine.give(folder, user, group)
}

fn partial(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(PARTIAL);
    PathBuf::from(name)
}

/// Replaces the file whole, or leaves it as it was.
pub fn write_file(
    machine: &impl Machine,
    path: &Path,
    content: &[u8],
    mode: u32,
    user: u32,
    group: u32,
) -> io::Result<()> {
    let partial = partial(path);
    remove_file(&partial)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(&partial)?;
    file.write_all(content)?;
    fs::set_permissions(&partial, Permissions::from_mode(mode))?;
    machine.give(&partial, user, group)?;
    file.sync_all()?;
    fs::rename(&partial, path)?;
    // Without this a power cut could undo the rename, after later steps had relied on it.
    File::open(path.parent().unwrap_or(path))?.sync_all()
}

/// Removes a file, or a link itself, along with what a stopped write left behind.
pub fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub fn remove_program(path: &Path) -> io::Result<()> {
    remove_file(&partial(path))?;
    remove_file(path)
}

/// Removes a folder with what is in it. Links in it are removed, not followed.
pub fn remove_folder(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Gives a folder and all in it to an account, for that account alone. A link, or a file that
/// has another name somewhere, does not belong there and is removed.
pub fn hand_over(machine: &impl Machine, folder: &Path, user: u32, group: u32) -> io::Result<()> {
    // The folder goes first, so that the account that had it can change nothing in it meanwhile.
    fs::set_permissions(folder, Permissions::from_mode(PRIVATE_FOLDER_MODE))?;
    machine.give(folder, user, group)?;
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let found = fs::symlink_metadata(&path)?;
        if found.is_dir() {
            hand_over(machine, &path, user, group)?;
        } else if found.is_file() && found.nlink() == 1 {
            fs::set_permissions(&path, Permissions::from_mode(PRIVATE_FILE_MODE))?;
            machine.give(&path, user, group)?;
        } else {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

/// The record of an earlier run, if there was one.
///
/// # Errors
/// Fails when there is a record that cannot be read: it is never written over.
pub fn read_record(paths: &InstallPaths) -> io::Result<Option<InstallationRecord>> {
    match fs::read(paths.record()) {
        Ok(bytes) => InstallationRecord::parse(&bytes)
            .map(Some)
            .map_err(|_malformed| io::Error::other("the installation record is damaged")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub fn write_record(
    machine: &impl Machine,
    paths: &InstallPaths,
    record: &InstallationRecord,
) -> io::Result<()> {
    write_file(
        machine,
        &paths.record(),
        &record.to_bytes(),
        PRIVATE_FILE_MODE,
        machine.administrator(),
        WHEEL,
    )
}

/// The content of an ordinary file. A link could be turned elsewhere after this look.
pub fn ordinary_file(path: &Path) -> Option<Vec<u8>> {
    let is_file = fs::symlink_metadata(path).is_ok_and(|found| found.is_file());
    is_file.then(|| fs::read(path).ok())?
}

/// The upgrade that is written down, if one is.
///
/// # Errors
/// Fails when there is a record that cannot be read.
pub fn read_upgrade(paths: &InstallPaths) -> io::Result<Option<UpgradeRecord>> {
    match fs::read(paths.upgrade_folder().join("record.json")) {
        Ok(bytes) => UpgradeRecord::parse(&bytes)
            .map(Some)
            .map_err(|_malformed| io::Error::other("the upgrade record is damaged")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Whether installing or removing now would cross an upgrade that is not over.
pub fn has_unfinished_upgrade(paths: &InstallPaths) -> bool {
    match read_upgrade(paths) {
        Ok(Some(record)) => record.stage != Stage::Finished,
        Ok(None) => false,
        // What cannot be read may be anything, so it counts.
        Err(_) => true,
    }
}

#[must_use]
pub fn sha256_hex(content: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(content) {
        // Writing to a string cannot fail.
        let _written = write!(hex, "{byte:02x}");
    }
    hex
}
