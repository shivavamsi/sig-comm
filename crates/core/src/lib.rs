#![forbid(unsafe_code)]

pub mod account;
pub mod admission;
pub mod chat_timer;
pub mod clock;
pub mod delivery_identity;
pub mod health;
pub mod host;
pub mod key_supply;
pub mod layout;
pub mod limits;
pub mod link;
pub mod log_event;
pub mod name;
pub mod pending;
pub mod phone_number;
pub mod protocol_error;
pub mod protocol_records;
pub mod readiness;
pub mod reconnect;
pub mod repair;
pub mod retry;
pub mod safe_text;
pub mod send_permission;
pub mod send_state;
pub mod sender_rate;
pub mod settings;
pub mod signal_service;
pub mod submission;
pub mod submission_answer;
pub mod text_message;
pub mod trust;

pub const PRODUCT: &str = "sig-comm";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
