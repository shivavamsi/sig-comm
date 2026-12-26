//! What a route, a message and a send are bound to: one contact, or one approved group.

use std::fmt;

use crate::link::AccountId;

/// The 16 bytes a chat is kept under. A direct chat has its contact's account ID, and a group the
/// first half of its group ID, which nobody can choose to be some account's.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChatId([u8; 16]);

impl ChatId {
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    #[must_use]
    pub const fn bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// The contact a direct chat is with. For a group it is nobody's account.
    #[must_use]
    pub const fn contact(self) -> AccountId {
        AccountId::from_bytes(self.0)
    }
}

impl From<AccountId> for ChatId {
    fn from(account: AccountId) -> Self {
        Self(*account.bytes())
    }
}

/// It identifies a person or a group, so it is not shown by accident.
impl fmt::Debug for ChatId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ChatId(..)")
    }
}
