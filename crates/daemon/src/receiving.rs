//! Hands what Signal delivers to the state, and keeps what cannot be taken yet.

use std::collections::VecDeque;
use std::time::SystemTime;

use sig_comm_core::limits::{
    MAXIMUM_ENVELOPE_BYTES, MAXIMUM_PENDING_ENVELOPES, MAXIMUM_QUEUED_ENVELOPE_BYTES,
};
use sig_comm_core::link::LinkNumber;
use sig_comm_core::signal_service::Envelope;
use tokio::sync::oneshot;

use crate::connection_task::Decisions;
use crate::state::{StateCommand, Verdict};

/// With as much waiting as this, one more message may find no room.
const NEARLY_FULL_BYTES: usize = MAXIMUM_QUEUED_ENVELOPE_BYTES - MAXIMUM_ENVELOPE_BYTES;
/// The last place is taken by the one that waits to get in.
const FULL_COUNT: usize = MAXIMUM_PENDING_ENVELOPES - 1;

/// What was delivered and could not be taken yet, in the order it came. It is let go with its
/// connection, and Signal delivers it again.
#[derive(Default)]
pub(crate) struct Held {
    waiting: VecDeque<(Envelope, SystemTime)>,
    is_paused: bool,
}

impl Held {
    /// Offers the state a message that has just arrived, after all that still wait.
    pub(crate) async fn take(
        &mut self,
        decisions: &impl Decisions,
        link: LinkNumber,
        envelope: Envelope,
        arrived: SystemTime,
    ) {
        self.waiting.push_back((envelope, arrived));
        self.retry(decisions, link).await;
    }

    /// Offers the state everything that waits, oldest first.
    pub(crate) async fn retry(&mut self, decisions: &impl Decisions, link: LinkNumber) {
        for _ in 0..self.waiting.len() {
            let Some((envelope, arrived)) = self.waiting.pop_front() else {
                break;
            };
            if let Some(kept) = settle(decisions, link, envelope, arrived).await {
                self.waiting.push_back((kept, arrived));
            }
        }
        let bytes: usize = self
            .waiting
            .iter()
            .map(|(envelope, _)| envelope.content().len())
            .sum();
        let is_full = self.waiting.len() >= FULL_COUNT || bytes > NEARLY_FULL_BYTES;
        self.note_pause(decisions, is_full).await;
    }

    /// The connection is gone, and what waited with it.
    pub(crate) async fn let_go(mut self, decisions: &impl Decisions) {
        self.note_pause(decisions, false).await;
    }

    async fn note_pause(&mut self, decisions: &impl Decisions, is_paused: bool) {
        if is_paused != self.is_paused {
            self.is_paused = is_paused;
            decisions
                .tell(StateCommand::ReceivingPaused(is_paused))
                .await;
        }
    }
}

/// Has the state judge a message, and gives back what is to be held.
async fn settle(
    decisions: &impl Decisions,
    link: LinkNumber,
    envelope: Envelope,
    arrived: SystemTime,
) -> Option<Envelope> {
    let (reply, verdict) = oneshot::channel();
    let judged = StateCommand::Incoming {
        link,
        envelope,
        arrived,
        reply,
    };
    decisions.tell(judged).await;
    match verdict.await.ok()? {
        Verdict::Acknowledge(envelope) => {
            // Should the connection be gone, Signal delivers it again.
            let _delivered_again = envelope.acknowledge();
            None
        }
        Verdict::Hold(envelope) => Some(envelope),
    }
}
