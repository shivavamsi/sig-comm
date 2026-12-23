#![forbid(unsafe_code)]

pub mod content;
pub mod release;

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
