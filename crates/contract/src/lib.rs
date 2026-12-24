#![forbid(unsafe_code)]

//! The messages exchanged with local programs, as they appear on the wire.

pub mod client;
pub mod control;
pub mod installation;
pub mod lines;
pub mod link;
pub mod notification;
pub mod rejection;
pub mod reload;
pub mod request;
pub mod response;
pub mod session;
pub mod status;
pub mod trust;
pub mod upgrade;
