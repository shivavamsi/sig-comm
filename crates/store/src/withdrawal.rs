//! Ending the sends that a change of trust or of assignments takes back.

use sig_comm_core::assignment::Routes;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::send_state::{FailureReason, SendId, SendOutcome};
use sig_comm_core::withdrawal::Withdrawn;

use crate::{Store, StoreError};

impl Store {
    /// Ends the sends that apps asked for under an assignment that is no longer among `routes`.
    /// Those with Signal are reported as awaited and end with their answer.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn stop_unrouted_sends(
        &mut self,
        link: LinkNumber,
        routes: &Routes,
    ) -> Result<Withdrawn, StoreError> {
        let unrouted = self.unrouted_sends(link, routes)?;
        self.end_sends(link, |send| {
            unrouted
                .contains(&send.id)
                .then_some(FailureReason::AccessRemoved)
        })
    }

    /// Ends what is left of each of `sends`, whose answer did not come in time. Returns how many
    /// of them were stopped, and which of those Signal may have taken.
    ///
    /// # Errors
    /// Fails when the data cannot be read or written.
    pub fn abandon_sends(
        &mut self,
        link: LinkNumber,
        sends: &[SendId],
    ) -> Result<(u64, Vec<SendId>), StoreError> {
        self.end_unanswered(link, sends, FailureReason::AccessRemoved)?;
        let (mut stopped, mut uncertain) = (0, Vec::new());
        for &send in sends {
            // shortcut: a result that its app takes over within the second is not counted, keep
            // the outcome aside if apps are that quick.
            let Some((_, result)) = self.send_result(send)? else {
                continue;
            };
            if result.outcome != SendOutcome::Sent {
                stopped += 1;
            }
            if result.outcome == SendOutcome::Unknown {
                uncertain.push(send);
            }
        }
        Ok((stopped, uncertain))
    }
}
