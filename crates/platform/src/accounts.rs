//! Which kind of account a user ID belongs to. Anything that cannot be found out is unknown.

use nix::unistd::{Group, Uid, User};
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_core::host::{Account, ROOT_USER};

use crate::private_files::effective_user_id;

/// Accounts below this user ID belong to the system.
const FIRST_ORDINARY_USER: u32 = if cfg!(target_os = "macos") {
    500
} else {
    1_000
};
const ADMINISTRATOR_GROUPS: [&str; 3] = ["admin", "sudo", "wheel"];

#[derive(Debug, Clone, Copy)]
pub struct AccountFacts<'a> {
    pub user_id: u32,
    pub name: &'a str,
    pub groups: &'a [u32],
    pub daemon_user: u32,
    pub administrator_groups: &'a [u32],
    pub first_ordinary_user: u32,
}

#[must_use]
pub fn classify(account: &AccountFacts<'_>) -> Account {
    let is_service = account.user_id == account.daemon_user
        || account.user_id < account.first_ordinary_user
        || account.name.starts_with('_')
        || account.name == "nobody";
    let is_administrator = account
        .groups
        .iter()
        .any(|group| account.administrator_groups.contains(group));
    if account.user_id == ROOT_USER {
        Account::Root
    } else if is_service {
        Account::Service
    } else if is_administrator {
        Account::Administrator
    } else {
        Account::Ordinary
    }
}

#[must_use]
pub fn look_up(user_id: u32) -> Account {
    let user = match User::from_uid(Uid::from_raw(user_id)) {
        Ok(Some(user)) => user,
        Ok(None) => return Account::Missing,
        Err(_) => return Account::Unknown,
    };
    let (Some(groups), Some(administrator_groups)) = (
        groups_of(&user.name, user.gid.as_raw()),
        administrator_groups(),
    ) else {
        return Account::Unknown;
    };
    classify(&AccountFacts {
        user_id,
        name: &user.name,
        groups: &groups,
        daemon_user: effective_user_id(),
        administrator_groups: &administrator_groups,
        first_ordinary_user: FIRST_ORDINARY_USER,
    })
}

/// The user ID of a named account, if there is one.
#[must_use]
pub fn user_id_of(name: &str) -> Option<u32> {
    let user = User::from_name(name).ok()??;
    Some(user.uid.as_raw())
}

/// The name of the account with this user ID, if there is one.
#[must_use]
pub fn account_name(user_id: u32) -> Option<String> {
    Some(User::from_uid(Uid::from_raw(user_id)).ok()??.name)
}

/// The identifier macOS gives an account for good. A new account gets another one even under the
/// same name and user ID.
#[cfg(target_os = "macos")]
#[must_use]
pub fn account_identity(user_id: u32) -> Option<AccountIdentity> {
    use std::path::Path;
    use std::time::Duration;

    use sig_comm_core::link::AccountId;

    let name = account_name(user_id).filter(|name| !name.starts_with('-'))?;
    let answer = crate::command::answer_of(
        Path::new("/usr/bin/dsmemberutil"),
        &["getuuid", "-U", &name],
        Duration::from_secs(5),
    )?;
    // The same written form as Signal's account IDs.
    let identifier = AccountId::parse(answer.trim())?;
    Some(AccountIdentity::from_bytes(*identifier.bytes()))
}

/// Only macOS is served. Elsewhere no account can be told from its successor, so none is admitted.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn account_identity(_user_id: u32) -> Option<AccountIdentity> {
    None
}

/// The groups that allow administration, among those this system has.
fn administrator_groups() -> Option<Vec<u32>> {
    let mut found = Vec::new();
    for name in ADMINISTRATOR_GROUPS {
        if let Some(group) = Group::from_name(name).ok()? {
            found.push(group.gid.as_raw());
        }
    }
    Some(found)
}

/// Every group of an account, including those it belongs to through another group. macOS answers
/// that only through `id`.
#[cfg(target_os = "macos")]
#[must_use]
pub fn groups_of(name: &str, _primary_group: u32) -> Option<Vec<u32>> {
    use std::path::Path;
    use std::time::Duration;

    if name.starts_with('-') {
        return None;
    }
    let answer = crate::command::answer_of(
        Path::new("/usr/bin/id"),
        &["-G", name],
        Duration::from_secs(5),
    )?;
    answer
        .split_whitespace()
        .map(|group| group.parse().ok())
        .collect()
}

/// Every group of an account.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn groups_of(name: &str, primary_group: u32) -> Option<Vec<u32>> {
    use std::ffi::CString;

    use nix::unistd::{Gid, getgrouplist};

    User::from_name(name).ok()??;
    let name = CString::new(name).ok()?;
    let groups = getgrouplist(&name, Gid::from_raw(primary_group)).ok()?;
    Some(groups.into_iter().map(Gid::as_raw).collect())
}
