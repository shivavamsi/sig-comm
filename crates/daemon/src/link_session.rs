//! One `link` command from its first question to its answer. The state decides at every step what
//! is still allowed; this talks to the administrator and to Signal.

use std::sync::Arc;

use sig_comm_contract::control::Answer;
use sig_comm_contract::link::{LinkDetails, LinkResult, Retirement};
use sig_comm_core::account::NewLink;
use sig_comm_core::limits::{
    LINK_ANSWER_TIME_LIMIT, LINK_CODE_LIFETIME, LINK_REGISTRATION_TIME_LIMIT,
};
use sig_comm_core::link::RetirementSummary;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::{LinkCode, LinkFailure, ScannedAccount, SignalService};
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use crate::connection_task::Decisions;
use crate::control_socket::Conversation;
use crate::state::{AttemptId, LinkCommand, LinkDenial, StateCommand};

/// The end of the command before it is done, with what to say if anyone is left to hear it.
struct Ended(Option<Answer>);

type Step<Done> = Result<Done, Ended>;

type ScanOf<Signal> = <<Signal as SignalService>::LinkCode as LinkCode>::Scan;

const PHONE_MAY_LIST_IT: &str = "On the phone, remove the unfinished device under Linked devices.";

fn refused(reason: &str, next_step: &str) -> Ended {
    Ended(Some(Answer::Refused {
        reason: reason.to_owned(),
        next_step: next_step.to_owned(),
    }))
}

fn denied(denial: LinkDenial) -> Ended {
    match denial {
        LinkDenial::Busy => refused(
            "Another linking attempt is in progress.",
            "Wait for it to finish, then try again.",
        ),
        LinkDenial::Blocked(reason) => refused(&reason.description(), reason.next_step()),
        LinkDenial::Expired => refused(
            "The linking attempt expired.",
            "Run `sudo sig-comm link` again.",
        ),
        LinkDenial::CountsChanged => refused(
            "What relinking would retire has changed.",
            "Run `sudo sig-comm link` again to see it.",
        ),
        LinkDenial::Unavailable => refused(
            "The link cannot be saved or read.",
            "Check `sudo sig-comm status`, then run `sudo sig-comm link` again.",
        ),
    }
}

fn failed(failure: LinkFailure) -> Ended {
    const AGAIN: &str = "Run `sudo sig-comm link` again.";
    match failure {
        LinkFailure::Unreachable => refused(
            "Signal cannot be reached.",
            "Check the network, then run `sudo sig-comm link` again.",
        ),
        LinkFailure::DelayRequested(length) => refused(
            &format!("Signal asked to wait {} seconds.", length.as_secs()),
            "Run `sudo sig-comm link` again after that.",
        ),
        LinkFailure::VersionExpired => {
            let reason = BlockReason::SignalVersionExpired;
            refused(&reason.description(), reason.next_step())
        }
        LinkFailure::BadAnswer => refused(
            "The answer from Signal or the phone could not be trusted.",
            AGAIN,
        ),
        LinkFailure::Refused => refused("Signal refused to add this device.", AGAIN),
        LinkFailure::TooManyDevices => refused(
            "The account has no room for another device.",
            "Remove one under Linked devices on the phone, then run `sudo sig-comm link` again.",
        ),
        LinkFailure::Uncertain => refused(
            "Signal may have added this device, but no usable answer arrived.",
            &format!("{PHONE_MAY_LIST_IT} Then run `sudo sig-comm link` again."),
        ),
    }
}

/// Signal has added the device by now, so the phone has something to tidy.
fn with_phone_note(Ended(answer): Ended) -> Ended {
    Ended(answer.map(|answer| match answer {
        Answer::Refused { reason, next_step } => Answer::Refused {
            reason,
            next_step: format!("{PHONE_MAY_LIST_IT} {next_step}"),
        },
        other => other,
    }))
}

const fn shown(summary: RetirementSummary) -> Retirement {
    Retirement {
        approvals: summary.approvals,
        waiting_events: summary.waiting_events,
        unfinished_sends: summary.unfinished_sends,
    }
}

struct Linking<Signal, Decider> {
    conversation: Conversation,
    signal: Arc<Signal>,
    decisions: Decider,
}

async fn ask<Reply: Send>(
    decisions: &impl Decisions,
    command: impl FnOnce(oneshot::Sender<Result<Reply, LinkDenial>>) -> LinkCommand + Send,
) -> Step<Reply> {
    let (reply, answer) = oneshot::channel();
    decisions.tell(StateCommand::Link(command(reply))).await;
    match answer.await {
        Ok(outcome) => outcome.map_err(denied),
        Err(_dropped) => Err(refused(
            "The daemon is stopping.",
            "Check the status once it has started again.",
        )),
    }
}

impl<Signal: SignalService, Decider: Decisions> Linking<Signal, Decider> {
    async fn confirm(&mut self, details: LinkDetails) -> Step<()> {
        match self.conversation.confirm(details.into_value()).await {
            Some(Ok(())) => Ok(()),
            Some(Err(refusal)) => Err(Ended(Some(refusal))),
            None => Err(Ended(None)),
        }
    }

    async fn run(
        &mut self,
        attempt: AttemptId,
        retirement: Option<RetirementSummary>,
    ) -> Step<LinkResult> {
        if let Some(summary) = retirement {
            self.confirm(LinkDetails::Retirement(shown(summary)))
                .await?;
            ask(&self.decisions, |reply| {
                LinkCommand::AcceptRetirement(attempt, reply)
            })
            .await?;
        }
        let scan = self.wait_for_scan(attempt).await?;
        let retirement = ask(&self.decisions, |reply| {
            LinkCommand::Scanned(attempt, reply)
        })
        .await?;
        let linked = LinkResult {
            phone_number: scan.phone_number().as_str().to_owned(),
            account_id: scan.account().to_string(),
        };
        self.confirm(LinkDetails::Account {
            phone_number: linked.phone_number.clone(),
            account_id: linked.account_id.clone(),
            retirement: retirement.map(shown),
        })
        .await?;
        ask(&self.decisions, |reply| {
            LinkCommand::AcceptAccount(attempt, reply)
        })
        .await?;
        let registering = LinkDetails::Registering.into_value();
        self.conversation.show(registering).await;
        let new = self.register(scan).await?;
        ask(&self.decisions, |reply| {
            LinkCommand::Activate(attempt, Box::new(new), reply)
        })
        .await
        .map_err(with_phone_note)?;
        Ok(linked)
    }

    /// Offers one code after another until a phone answers or the attempt ends.
    async fn wait_for_scan(&mut self, attempt: AttemptId) -> Step<ScanOf<Signal>> {
        loop {
            ask(&self.decisions, |reply| {
                LinkCommand::Remaining(attempt, reply)
            })
            .await?;
            let offering = timeout(LINK_ANSWER_TIME_LIMIT, self.signal.offer_link());
            let mut code = tokio::select! {
                offered = offering => offered
                    .unwrap_or(Err(LinkFailure::Unreachable))
                    .map_err(failed)?,
                interruption = self.conversation.interrupted() => {
                    return Err(Ended(interruption));
                }
            };
            // Offering takes a while, so the time left is read again for what is shown.
            let remaining = ask(&self.decisions, |reply| {
                LinkCommand::Remaining(attempt, reply)
            })
            .await?;
            let details = LinkDetails::Scan {
                code: code.url().to_owned(),
                seconds_left: u64::try_from(remaining.as_millis().div_ceil(1_000))
                    .unwrap_or(u64::MAX),
            };
            self.conversation.show(details.into_value()).await;
            let outcome = tokio::select! {
                scan = code.scanned() => Ok(Some(scan)),
                () = sleep(LINK_CODE_LIFETIME.min(remaining)) => Ok(None),
                interruption = self.conversation.interrupted() => Err(Ended(interruption)),
            };
            code.close().await;
            if let Some(scan) = outcome? {
                return scan.map_err(failed);
            }
        }
    }

    /// A caller who leaves now does not stop this: the phone may already list the device.
    async fn register(&mut self, scan: ScanOf<Signal>) -> Step<NewLink> {
        let registering = timeout(LINK_REGISTRATION_TIME_LIMIT, self.signal.register(scan));
        tokio::select! {
            biased;
            () = self.conversation.stopping() => Err(refused(
                "The daemon is stopping.",
                &format!("{PHONE_MAY_LIST_IT} Then try again once it has started again."),
            )),
            outcome = registering => outcome
                .unwrap_or(Err(LinkFailure::Uncertain))
                .map_err(failed),
        }
    }
}

/// Runs one `link` command and answers it.
pub async fn conduct<Signal: SignalService, Decider: Decisions>(
    conversation: Conversation,
    signal: Arc<Signal>,
    decisions: Decider,
) {
    let mut linking = Linking {
        conversation,
        signal,
        decisions,
    };
    let answer = match ask(&linking.decisions, LinkCommand::Begin).await {
        Ok(begun) => {
            let outcome = linking.run(begun.attempt, begun.retirement).await;
            let ending = StateCommand::Link(LinkCommand::End(begun.attempt));
            linking.decisions.tell(ending).await;
            match outcome {
                Ok(linked) => Some(Answer::Ok {
                    result: linked.into_value(),
                }),
                Err(Ended(answer)) => answer,
            }
        }
        Err(Ended(answer)) => answer,
    };
    if let Some(answer) = answer {
        linking.conversation.finish(answer).await;
    }
}
