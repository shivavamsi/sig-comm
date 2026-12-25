//! The hidden account the daemon runs as: no password, shell or home folder of its own.

use std::io;
use std::path::Path;
use std::time::Duration;

use nix::unistd::{Gid, Group, Uid, User};
use sig_comm_core::installation::FoundAccount;

use crate::command::succeeds;

const DIRECTORY_COMMAND: &str = "/usr/bin/dscl";
const TIME_LIMIT: Duration = Duration::from_secs(30);
const REAL_NAME: &str = "sig-comm service";

/// The user and the group of this name, if there are any.
///
/// # Errors
/// Fails when the computer cannot tell.
pub fn find(name: &str) -> io::Result<FoundAccount> {
    let user = User::from_name(name)?;
    let group = Group::from_name(name)?;
    Ok(FoundAccount {
        user_id: user.map(|user| user.uid.as_raw()),
        group_id: group.map(|group| group.gid.as_raw()),
    })
}

/// Whether no user has this ID.
///
/// # Errors
/// Fails when the computer cannot tell.
pub fn is_free_user_id(id: u32) -> io::Result<bool> {
    Ok(User::from_uid(Uid::from_raw(id))?.is_none())
}

/// Whether no group has this ID.
///
/// # Errors
/// Fails when the computer cannot tell.
pub fn is_free_group_id(id: u32) -> io::Result<bool> {
    Ok(Group::from_gid(Gid::from_raw(id))?.is_none())
}

/// Creates the user and its group, or sets each of their properties again.
///
/// # Errors
/// Fails at the first property that cannot be set.
pub fn create(name: &str, id: u32) -> io::Result<()> {
    let id = id.to_string();
    let group = format!("/Groups/{name}");
    let user = format!("/Users/{name}");
    let properties = [
        (&group, "PrimaryGroupID", id.as_str()),
        (&group, "RealName", REAL_NAME),
        (&group, "Password", "*"),
        (&user, "UniqueID", id.as_str()),
        (&user, "PrimaryGroupID", id.as_str()),
        (&user, "UserShell", "/usr/bin/false"),
        (&user, "NFSHomeDirectory", "/var/empty"),
        (&user, "RealName", REAL_NAME),
        (&user, "Password", "*"),
        (&user, "IsHidden", "1"),
    ];
    for (record, key, value) in properties {
        change(&[".", "-create", record, key, value])?;
    }
    Ok(())
}

/// # Errors
/// Fails when the user or the group is there and cannot be removed.
pub fn remove(name: &str) -> io::Result<()> {
    let found = find(name)?;
    if found.user_id.is_some() {
        change(&[".", "-delete", &format!("/Users/{name}")])?;
    }
    if found.group_id.is_some() {
        change(&[".", "-delete", &format!("/Groups/{name}")])?;
    }
    Ok(())
}

fn change(arguments: &[&str]) -> io::Result<()> {
    if succeeds(Path::new(DIRECTORY_COMMAND), arguments, TIME_LIMIT) {
        Ok(())
    } else {
        let asked = arguments.join(" ");
        Err(io::Error::other(format!("`dscl {asked}` failed")))
    }
}
