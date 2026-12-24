//! What follows a change that took work back: the answers still on their way are waited for, and
//! the administrator is told what went.

use sig_comm_contract::control::Answer;
use sig_comm_contract::reload::Withdrawal;
use sig_comm_core::limits::WITHDRAWN_ANSWER_WAIT;
use sig_comm_core::withdrawal::Withdrawn;
use tokio::sync::oneshot;
use tokio::time::sleep;

use crate::state::StateCommand;
use crate::state_thread::StateQueue;

/// Ends what Signal does not answer for in time, and returns the whole of what was taken back.
pub(crate) async fn finish(queue: &StateQueue<StateCommand>, withdrawn: Withdrawn) -> Withdrawal {
    let mut report = Withdrawal {
        discarded_messages: withdrawn.discarded_messages,
        stopped_sends: withdrawn.stopped_sends,
        uncertain_sends: Vec::new(),
    };
    if withdrawn.awaited.is_empty() {
        return report;
    }
    // shortcut: the whole second also when the answer comes sooner, wake on it if changes must be quick.
    sleep(WITHDRAWN_ANSWER_WAIT).await;
    let (reply, answer) = oneshot::channel();
    let command = StateCommand::Abandon(withdrawn.awaited.clone(), reply);
    queue.submit_waiting(command).await;
    // One that could not be recorded may still reach its recipient, and is said to.
    let (stopped, uncertain) = answer
        .await
        .ok()
        .flatten()
        .unwrap_or((0, withdrawn.awaited));
    report.stopped_sends = report.stopped_sends.saturating_add(stopped);
    report.uncertain_sends = uncertain.iter().map(ToString::to_string).collect();
    report
}

/// The answer that carries `report`, or says nothing more when nothing was taken back.
pub(crate) fn answer(report: Withdrawal) -> Answer {
    if report == Withdrawal::default() {
        Answer::done()
    } else {
        Answer::Ok {
            result: report.into_value(),
        }
    }
}
