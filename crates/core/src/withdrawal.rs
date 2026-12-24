//! What a change of trust or of assignments takes back.

use crate::assignment::{AssignmentId, Routes};
use crate::send_state::SendId;

/// Whether work accepted under `assignment` may still go on. A chat that moves, and an app whose
/// computer account is replaced, get new assignments, so nothing that waits follows them.
#[must_use]
pub fn still_covered(routes: &Routes, assignment: AssignmentId) -> bool {
    routes
        .assignments
        .iter()
        .any(|current| current.id == assignment)
}

/// What one change took back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Withdrawn {
    /// Messages that no app had taken over.
    pub discarded_messages: u64,
    pub stopped_sends: u64,
    /// Sends the change reaches that are with Signal, whose answer is still to come.
    pub awaited: Vec<SendId>,
}

impl Withdrawn {
    pub fn add(&mut self, other: Self) {
        self.discarded_messages = self
            .discarded_messages
            .saturating_add(other.discarded_messages);
        self.stopped_sends = self.stopped_sends.saturating_add(other.stopped_sends);
        self.awaited.extend(other.awaited);
    }
}
