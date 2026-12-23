#![forbid(unsafe_code)]

pub mod connection;
pub mod content;
mod devices;
pub mod envelope;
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
}
