//! The order in which what is owed to an app is written on one connection: first what waited when
//! the app introduced itself, then one `replay_end`, then what came since. The end is put off
//! while something that waited is held back, though not for ever.

use std::collections::BTreeSet;

use crate::text_message::EventId;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Event(EventId),
    ReplayEnd,
}

/// How far one connection has come.
#[derive(Debug, Default)]
pub struct Replay {
    waited: BTreeSet<EventId>,
    /// Owed still, so that no more than what waits is ever kept.
    written: BTreeSet<EventId>,
    has_ended: bool,
    is_overdue: bool,
}

impl Replay {
    /// `waited` is what was owed when the app introduced itself.
    #[must_use]
    pub fn new(waited: impl IntoIterator<Item = EventId>) -> Self {
        Self {
            waited: waited.into_iter().collect(),
            ..Self::default()
        }
    }

    /// The end is no longer put off for what is held back.
    pub fn stop_waiting(&mut self) {
        self.is_overdue = true;
    }

    /// What to write now, given all that is still owed in the order it was saved, and what of it
    /// may not be written yet.
    pub fn next(&mut self, owed: &[EventId], held: &BTreeSet<EventId>) -> Option<Next> {
        let still_owed: BTreeSet<EventId> = owed.iter().copied().collect();
        self.written.retain(|event| still_owed.contains(event));
        let is_replaying = !self.has_ended;
        let due = owed.iter().find(|&event| {
            !self.written.contains(event)
                && !held.contains(event)
                && (!is_replaying || self.waited.contains(event))
        });
        if let Some(&event) = due {
            self.written.insert(event);
            return Some(Next::Event(event));
        }
        if is_replaying {
            // Nothing is due, so what waited and is not yet written is held back.
            let is_held = owed
                .iter()
                .any(|event| self.waited.contains(event) && !self.written.contains(event));
            if is_held && !self.is_overdue {
                return None;
            }
            self.has_ended = true;
            self.waited.clear();
            return Some(Next::ReplayEnd);
        }
        None
    }
}
