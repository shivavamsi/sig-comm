//! The disappearing-message timer of a chat, as the messages in it tell it.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatTimer {
    /// Zero when messages stay.
    pub seconds: u32,
    /// Raised by every change, so that an old message cannot bring back an old timer.
    pub version: u32,
}

impl ChatTimer {
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.seconds > 0
    }

    /// What is to be known once `seen` has arrived, when that differs from `known`.
    #[must_use]
    pub fn updated(known: Option<Self>, seen: Self) -> Option<Self> {
        match known {
            Some(known) if seen.version < known.version || seen == known => None,
            _ => Some(seen),
        }
    }
}
