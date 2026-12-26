//! Asks Signal over the open connection about the groups the state wants to know of, one at a time.

use std::convert::Infallible;

use sig_comm_core::limits::GROUP_ASKING_PAUSE;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::signal_service::SignalRequests;
use tokio::sync::{oneshot, watch};
use tokio::time::{sleep, timeout};

use crate::connection_task::Decisions;
use crate::state::{GroupCommand, StateCommand};

pub(crate) async fn answer_about_groups(
    decisions: &impl Decisions,
    requests: impl SignalRequests,
    link: LinkNumber,
    mut wanted: watch::Receiver<()>,
) -> Infallible {
    loop {
        // What is wanted from here on ends the wait that may follow.
        wanted.mark_unchanged();
        let (reply, lookup) = oneshot::channel();
        let next = GroupCommand::Next(link, reply);
        decisions.tell(StateCommand::Group(next)).await;
        let Ok(Some(lookup)) = lookup.await else {
            // What waits out a pause or a delay is looked at again once that may be over.
            if let Ok(Err(_nothing_more_is_wanted)) =
                timeout(GROUP_ASKING_PAUSE, wanted.changed()).await
            {
                sleep(GROUP_ASKING_PAUSE).await;
            }
            continue;
        };
        let answer = requests.group(lookup.ours, lookup.key).await;
        let looked = GroupCommand::Looked(link, lookup, answer);
        decisions.tell(StateCommand::Group(looked)).await;
    }
}
