#![forbid(unsafe_code)]

/// The official library that is built in, and the day its release was published.
pub const LIBSIGNAL_VERSION: &str = "0.108.8";
pub const LIBSIGNAL_RELEASED: &str = "2026-12-02";

pub mod connection;
pub mod content;
mod devices;
pub mod envelope;
pub mod groups;
pub mod identity;
mod intake;
mod key_requests;
pub mod key_upload;
pub mod provisioning;
mod register_device;
pub mod release;
pub mod sender;
pub mod sessions;
#[cfg(feature = "simulation")]
pub mod simulation;
mod styles;
mod submit;
pub mod sync;
pub mod transport;

/// Generated from Signal's definitions in `protos/`.
#[allow(
    clippy::all,
    clippy::pedantic,
    dead_code,
    reason = "generated code, mostly unused so far"
)]
mod proto {
    include!(concat!(env!("OUT_DIR"), "/signalservice.rs"));

    /// The definitions of the group service, which have a package of their own.
    pub mod groups {
        include!(concat!(env!("OUT_DIR"), "/signal.rs"));
    }
}
