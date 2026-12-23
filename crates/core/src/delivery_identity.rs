//! What tells one delivery from another: the link it came over and the ID Signal's server gave it.
//! Sender and time would not do, as two messages may share both.

use crate::link::{AccountId, LinkNumber};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ServerId([u8; 16]);

impl ServerId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Reads the written form of a UUID, and nothing else.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        AccountId::parse(text).map(|id| Self(*id.bytes()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryIdentity {
    pub link: LinkNumber,
    pub server_id: ServerId,
}

impl DeliveryIdentity {
    /// The key it is stored under.
    #[must_use]
    pub fn key(self) -> Vec<u8> {
        self.link.key(self.server_id.bytes())
    }
}
