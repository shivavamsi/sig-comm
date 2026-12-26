//! Submits over the open connection what the state prepares, one submission at a time, and reports
//! each answer.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use sig_comm_core::host::HostSystem;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::signal_service::SignalRequests;
use tokio::sync::{oneshot, watch};
use tokio::time::{sleep, timeout};

use crate::connection_task::{CONNECTION_CHECK_INTERVAL, Decisions};
use crate::state::{SendCommand, SendStep, StateCommand, check_send_accounts};

/// Waits until something is queued, and no longer than `length`.
async fn pause(queued: &mut watch::Receiver<()>, length: Duration) {
    if let Ok(Err(_nothing_more_is_queued)) = timeout(length, queued.changed()).await {
        sleep(length).await;
    }
}

pub(crate) async fn send_waiting(
    decisions: &impl Decisions,
    requests: impl SignalRequests,
    host: Arc<dyn HostSystem>,
    link: LinkNumber,
    mut queued: watch::Receiver<()>,
) -> Infallible {
    loop {
        // What is queued from here on ends the wait that may follow.
        queued.mark_unchanged();
        let (reply, apps) = oneshot::channel();
        decisions
            .tell(StateCommand::Send(SendCommand::Accounts { link, reply }))
            .await;
        let apps = apps.await.unwrap_or_default();
        let host = Arc::clone(&host);
        let accounts = tokio::task::spawn_blocking(move || check_send_accounts(&*host, apps))
            .await
            .unwrap_or_default();
        let (reply, step) = oneshot::channel();
        let next = SendCommand::Next {
            link,
            accounts,
            reply,
        };
        decisions.tell(StateCommand::Send(next)).await;
        let done = match step.await.unwrap_or(SendStep::Wait(Duration::MAX)) {
            SendStep::Submit {
                send,
                number,
                submission,
            } => SendCommand::Answered {
                link,
                send,
                number,
                answer: requests.submit(submission).await,
            },
            SendStep::Copy {
                send,
                number,
                submission,
            } => SendCommand::Copied {
                link,
                send,
                number,
                answer: requests.submit(submission).await,
            },
            SendStep::AskAgain(submission) => SendCommand::AskedAgain {
                link,
                contact: submission.destination,
                answer: requests.submit(submission).await,
            },
            SendStep::CheckGroup(check) => {
                let answer = requests.group(check.ours, check.key).await;
                SendCommand::GroupChecked {
                    link,
                    check,
                    answer,
                }
            }
            SendStep::LookUp(account) => SendCommand::Devices {
                link,
                account,
                looked_up: requests.device_keys(account).await,
            },
            SendStep::Wait(length) => {
                pause(&mut queued, length.min(CONNECTION_CHECK_INTERVAL)).await;
                continue;
            }
        };
        decisions.tell(StateCommand::Send(done)).await;
    }
}
