#![forbid(unsafe_code)]

//! Everything specific to an operating system.

pub mod accounts;
pub mod awake_time;
pub mod caller;
mod command;
pub mod disk_encryption;
pub mod network;
pub mod private_files;
pub mod protected_file;
pub mod random;

use std::fs::File;
use std::os::fd::BorrowedFd;
use std::path::Path;

use sig_comm_core::health::DiskEncryption;
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault, ROOT_USER};

/// The computer the program is running on.
#[derive(Debug, Clone, Copy, Default)]
pub struct Host;

impl HostSystem for Host {
    fn disk_encryption(&self) -> DiskEncryption {
        disk_encryption::check(
            Path::new(disk_encryption::STATUS_COMMAND),
            disk_encryption::CHECK_TIME_LIMIT,
        )
    }

    fn caller(&self, connection: BorrowedFd<'_>) -> Caller {
        caller::peer_user(connection)
    }

    fn account(&self, user_id: u32) -> Account {
        accounts::look_up(user_id)
    }

    fn open_protected_file(&self, path: &Path) -> Result<File, ProtectionFault> {
        protected_file::open_protected_file(path, ROOT_USER, private_files::effective_group_id())
    }

    fn has_usable_network(&self) -> bool {
        network::has_usable_network()
    }
}
