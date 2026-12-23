//! Who sent a message, and the keys of Signal's that vouch for the sender of a sealed one.

use std::pin::pin;
use std::task::{Context, Poll, Waker};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use libsignal_protocol::PublicKey;
use sig_comm_core::link::AccountId;
use sig_comm_core::trust::{IDENTITY_BYTES, Identity};

/// As Signal's Android app ships them: `UNIDENTIFIED_SENDER_TRUST_ROOTS` in
/// `app/build.gradle.kts`.
const PRODUCTION_TRUST_ROOTS: [&str; 2] = [
    "BXu6QIKVz5MA8gstzfOgRQGqyLqOwNKHL6INkv3IHWMF",
    "BUkY0I+9+oPgDCn4+Ac6Iu813yvqkDr/ga8DzLxFxuk6",
];

/// # Panics
/// Never, as the built-in keys are well formed.
#[must_use]
pub fn production_trust_roots() -> Vec<[u8; IDENTITY_BYTES]> {
    PRODUCTION_TRUST_ROOTS
        .iter()
        .map(|root| {
            STANDARD
                .decode(root)
                .ok()
                .and_then(|bytes| bytes.try_into().ok())
                .expect("a built-in key of the right length")
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    pub account: AccountId,
    /// The identity that came with the message, when one did.
    pub identity: Option<Identity>,
}

pub(crate) fn identity_of(key: &PublicKey) -> Option<Identity> {
    Identity::from_bytes(&key.serialize())
}

/// Runs a library step that never has to wait, because all it needs is in memory.
pub(crate) fn at_once<Outcome>(step: impl Future<Output = Outcome>) -> Option<Outcome> {
    match pin!(step).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(outcome) => Some(outcome),
        Poll::Pending => None,
    }
}
