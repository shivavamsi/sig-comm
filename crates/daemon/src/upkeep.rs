//! Keeps our keys supplied over the open connection. The state decides what is made and saves it;
//! this only asks Signal and uploads.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::SystemTime;

use sig_comm_core::clock::Clock;
use sig_comm_core::key_supply::UPKEEP_CHECK_INTERVAL;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::signal_service::{RequestFailure, SignalRequests};
use tokio::sync::oneshot;
use tokio::time::{MissedTickBehavior, interval};

use crate::connection_task::{CONNECTION_CHECK_INTERVAL, Decisions};
use crate::log_files::record;
use crate::state::{StateCommand, UpkeepCommand};

/// Asks how many one-time keys Signal holds, and uploads what the state answers with.
async fn supply(
    decisions: &impl Decisions,
    requests: &impl SignalRequests,
    link: LinkNumber,
    identity: OurIdentity,
) -> Result<(), RequestFailure> {
    let counts = requests.key_counts(identity).await?;
    let (reply, planned) = oneshot::channel();
    let plan = UpkeepCommand::Plan {
        link,
        identity,
        counts,
        reply,
    };
    decisions.tell(StateCommand::Upkeep(plan)).await;
    let Ok(Some(upload)) = planned.await else {
        return Ok(());
    };
    let outcome = requests.upload_keys(identity, upload).await;
    let told = match outcome {
        Ok(()) => {
            record(LogEvent::KeysUploaded);
            Some(UpkeepCommand::Uploaded { link, identity })
        }
        Err(RequestFailure::Refused) => Some(UpkeepCommand::Refused { link, identity }),
        // It may have arrived, so it is offered again.
        Err(_) => None,
    };
    if let Some(command) = told {
        decisions.tell(StateCommand::Upkeep(command)).await;
    }
    outcome
}

/// Whether the state allows the keys to be seen to now.
async fn may_maintain(decisions: &impl Decisions, link: LinkNumber) -> bool {
    let (reply, answer) = oneshot::channel();
    let asked = UpkeepCommand::MayMaintain { link, reply };
    decisions.tell(StateCommand::Upkeep(asked)).await;
    answer.await.unwrap_or(false)
}

/// Sees to the keys at once and then every six hours of calendar time, so that sleep counts.
pub(crate) async fn keep_keys_supplied(
    decisions: &impl Decisions,
    requests: impl SignalRequests,
    clock: Arc<dyn Clock>,
    link: LinkNumber,
) -> Infallible {
    let mut ticks = interval(CONNECTION_CHECK_INTERVAL);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_look: Option<SystemTime> = None;
    loop {
        ticks.tick().await;
        let now = clock.now();
        let is_recent = last_look.is_some_and(|last| {
            now.duration_since(last)
                .is_ok_and(|since| since < UPKEEP_CHECK_INTERVAL)
        });
        if is_recent || !may_maintain(decisions, link).await {
            continue;
        }
        last_look = Some(now);
        for identity in OurIdentity::ALL {
            let Err(failure) = supply(decisions, &requests, link, identity).await else {
                continue;
            };
            record(LogEvent::KeyRequestFailed(failure));
            if let RequestFailure::DelayRequested(length) = failure {
                let asked = UpkeepCommand::AskedToWait(length);
                decisions.tell(StateCommand::Upkeep(asked)).await;
                break;
            }
        }
        // A wait, or doubt about the time, may have begun meanwhile. It then looks again as
        // soon as that is over.
        if !may_maintain(decisions, link).await {
            last_look = None;
        }
    }
}
