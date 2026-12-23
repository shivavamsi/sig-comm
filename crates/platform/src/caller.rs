//! Who is on the other end of a local connection, as the operating system reports it.

use std::os::fd::BorrowedFd;

use sig_comm_core::host::Caller;

#[must_use]
pub fn peer_user(connection: BorrowedFd<'_>) -> Caller {
    effective_peer_user(connection).map_or(Caller::Unknown, Caller::User)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn effective_peer_user(connection: BorrowedFd<'_>) -> Option<u32> {
    use nix::sys::socket::{getsockopt, sockopt::PeerCredentials};

    getsockopt(&connection, PeerCredentials)
        .ok()
        .map(|credentials| credentials.uid())
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn effective_peer_user(connection: BorrowedFd<'_>) -> Option<u32> {
    nix::unistd::getpeereid(connection)
        .ok()
        .map(|(user, _group)| user.as_raw())
}
