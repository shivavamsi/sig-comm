//! The trust commands. Each asks the state, then Signal, shows the administrator what was found
//! and, once confirmed, asks both again before anything is saved.

use std::sync::Arc;

use sig_comm_contract::control::Answer;
use sig_comm_contract::trust::{SafetyCheck, Verified};
use sig_comm_core::limits::IDENTITY_LOOKUP_TIME_LIMIT;
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::{IdentityFailure, SignalService};
use sig_comm_core::trust::{ApprovalRefusal, Identity};
use sig_comm_signal::identity::safety_number;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use crate::control_socket::{Outcome, refused, stopping_refusal};
use crate::handover;
use crate::serve::ask_state;
use crate::state::{StateCommand, Subject, TrustCommand, TrustDenial};
use crate::state_thread::StateQueue;

fn denied(denial: TrustDenial) -> Answer {
    let (reason, next_step) = match denial {
        TrustDenial::Blocked(reason) => return blocked(&reason),
        TrustDenial::Refused(ApprovalRefusal::NotPending) => (
            "That account has not written, or is already a contact.",
            "Ask them to send a message, then check `sudo sig-comm pending`.",
        ),
        TrustDenial::Refused(ApprovalRefusal::NameInUse) => {
            ("That name is already used.", "Choose another name.")
        }
        TrustDenial::Refused(ApprovalRefusal::TooManyContacts) => (
            "There are already 500 contacts.",
            "Remove one with `sudo sig-comm untrust`.",
        ),
        TrustDenial::UnknownName | TrustDenial::Refused(ApprovalRefusal::UnknownName) => {
            ("No contact has that name.", "Check `sudo sig-comm list`.")
        }
        TrustDenial::NamedInSettings(app) => {
            return refused(
                &format!(
                    "apps.{app}.chats in the settings file has the old name without the new one. \
                     Nothing was changed."
                ),
                "Write both names there and run the command again. Then remove the old one.",
            );
        }
        TrustDenial::Changed => (
            "The contact or the link changed meanwhile. Nothing was changed.",
            "Run the command again.",
        ),
        TrustDenial::Full => (
            "There is no room to save the change.",
            "Free space or raise data_budget_mb, then try again.",
        ),
        TrustDenial::Unavailable => (
            "The data cannot be read or written.",
            "Check the data folder and the disk.",
        ),
    };
    refused(reason, next_step)
}

fn blocked(reason: &BlockReason) -> Answer {
    refused(&reason.description(), reason.next_step())
}

fn lookup_refusal(failure: IdentityFailure) -> Answer {
    match failure {
        IdentityFailure::Unreachable => refused(
            "Signal could not be reached.",
            "Check the network, then run the command again.",
        ),
        IdentityFailure::DelayRequested(length) => refused(
            &format!(
                "Signal asked to wait {} seconds before this is looked up again.",
                length.as_secs()
            ),
            "Run the command again after that.",
        ),
        IdentityFailure::NoSuchAccount => refused(
            "Signal has no account under that ID.",
            "Check the ID against `sudo sig-comm pending`.",
        ),
        IdentityFailure::BadAnswer => refused(
            "Signal's answer cannot be read.",
            "Try again later. Upgrade sig-comm if it goes on.",
        ),
        IdentityFailure::VersionExpired => blocked(&BlockReason::SignalVersionExpired),
    }
}

fn changed_while_shown() -> Answer {
    refused(
        "The identity changed while it was shown. Nothing was changed.",
        "Run the command again and compare the new safety number.",
    )
}

fn number_of(subject: &Subject, identity: Identity) -> Result<String, Answer> {
    safety_number(
        subject.ours.bytes(),
        subject.our_identity,
        subject.account.bytes(),
        identity,
    )
    .ok_or_else(|| {
        refused(
            "No safety number can be made from these identities.",
            "Try again later.",
        )
    })
}

fn name_of(text: &str) -> Result<Name, Answer> {
    Name::parse(text).ok_or_else(|| {
        refused(
            "A name is 1 to 32 lowercase letters, digits or hyphens.",
            "Choose such a name.",
        )
    })
}

fn settled(outcome: Result<Outcome, Answer>) -> Outcome {
    outcome.unwrap_or_else(Outcome::Answer)
}

/// What one trust command works with.
pub(crate) struct TrustCommands<Signal> {
    pub queue: StateQueue<StateCommand>,
    pub signal: Arc<Signal>,
    pub stopping: watch::Receiver<bool>,
}

impl<Signal: SignalService> TrustCommands<Signal> {
    async fn state<Reply: Send>(
        &self,
        command: impl FnOnce(oneshot::Sender<Result<Reply, TrustDenial>>) -> TrustCommand + Send,
    ) -> Result<Reply, Answer> {
        ask_state(&self.queue, |reply| StateCommand::Trust(command(reply)))
            .await?
            .map_err(denied)
    }

    /// The identity Signal holds now, given up on when the daemon stops.
    async fn identity(&mut self, account: AccountId) -> Result<Identity, Answer> {
        let lookup = timeout(
            IDENTITY_LOOKUP_TIME_LIMIT,
            self.signal.fetch_identity(account),
        );
        let found = tokio::select! {
            found = lookup => found.unwrap_or(Err(IdentityFailure::Unreachable)),
            _ = self.stopping.wait_for(|&is_stopping| is_stopping) => {
                return Err(stopping_refusal());
            }
        };
        match found {
            Ok(identity) => Ok(identity),
            Err(failure) => {
                if failure == IdentityFailure::VersionExpired {
                    self.queue
                        .submit_waiting(StateCommand::VersionExpired)
                        .await;
                }
                Err(lookup_refusal(failure))
            }
        }
    }

    pub async fn approve(self, account_id: &str, alias: &str) -> Outcome {
        settled(self.proposed_approval(account_id, alias).await)
    }

    async fn proposed_approval(mut self, account_id: &str, alias: &str) -> Result<Outcome, Answer> {
        let account = AccountId::as_written(account_id).ok_or_else(|| {
            refused(
                "That is not an account ID as `pending` shows it.",
                "Copy the account ID from `sudo sig-comm pending`.",
            )
        })?;
        let name = name_of(alias)?;
        let proposed = name.clone();
        let subject = self
            .state(|reply| TrustCommand::ProposeApproval(account, proposed, reply))
            .await?;
        let shown = self.identity(account).await?;
        let check = SafetyCheck {
            alias: name.to_string(),
            account_id: account.to_string(),
            safety_number: number_of(&subject, shown)?,
            is_suspended: subject.is_suspended,
        };
        Ok(Outcome::confirm(check.into_value(), move || async move {
            match self.identity(account).await {
                Ok(current) if current == shown => self
                    .state(|reply| TrustCommand::Approve(subject, name, shown, reply))
                    .await
                    .map_or_else(
                        |refusal| refusal,
                        |contact| Answer::Ok {
                            result: contact.into_value(),
                        },
                    ),
                Ok(_) => changed_while_shown(),
                Err(refusal) => refusal,
            }
        }))
    }

    pub async fn verify(self, alias: &str) -> Outcome {
        settled(self.proposed_verification(alias).await)
    }

    async fn proposed_verification(mut self, alias: &str) -> Result<Outcome, Answer> {
        let name = name_of(alias)?;
        let proposed = name.clone();
        let verification = self
            .state(|reply| TrustCommand::ProposeVerification(proposed, reply))
            .await?;
        let subject = verification.subject;
        let shown = self.identity(subject.account).await?;
        let is_suspended = self
            .state(|reply| TrustCommand::Judge(subject, shown, reply))
            .await?;
        let safety_number = number_of(&subject, shown)?;
        if !is_suspended {
            let unchanged = Verified {
                alias: name.to_string(),
                safety_number,
                has_resumed: false,
            };
            return Ok(Outcome::Answer(Answer::Ok {
                result: unchanged.into_value(),
            }));
        }
        let check = SafetyCheck {
            alias: name.to_string(),
            account_id: subject.account.to_string(),
            safety_number: safety_number.clone(),
            is_suspended,
        };
        Ok(Outcome::confirm(check.into_value(), move || async move {
            match self.identity(subject.account).await {
                Ok(current) if current == shown => {
                    let resumed = Verified {
                        alias: name.to_string(),
                        safety_number,
                        has_resumed: true,
                    };
                    self.state(|reply| TrustCommand::Verify(verification, shown, reply))
                        .await
                        .map_or_else(
                            |refusal| refusal,
                            |()| Answer::Ok {
                                result: resumed.into_value(),
                            },
                        )
                }
                Ok(_) => changed_while_shown(),
                Err(refusal) => refusal,
            }
        }))
    }

    pub async fn untrust(self, alias: &str) -> Outcome {
        let name = match name_of(alias) {
            Ok(name) => name,
            Err(refusal) => return Outcome::Answer(refusal),
        };
        let removed = self.state(|reply| TrustCommand::Untrust(name, reply)).await;
        Outcome::Answer(match removed {
            Ok(withdrawn) => handover::answer(handover::finish(&self.queue, withdrawn).await),
            Err(refusal) => refusal,
        })
    }

    pub async fn rename(self, alias: &str, new_alias: &str) -> Outcome {
        let (name, new_name) = match (name_of(alias), name_of(new_alias)) {
            (Ok(name), Ok(new_name)) => (name, new_name),
            (Err(refusal), _) | (_, Err(refusal)) => return Outcome::Answer(refusal),
        };
        let renamed = self
            .state(|reply| TrustCommand::Rename(name, new_name, reply))
            .await;
        Outcome::Answer(renamed.map_or_else(|refusal| refusal, |()| Answer::done()))
    }

    pub async fn pending(self) -> Outcome {
        let answer = self.state(TrustCommand::Pending).await;
        Outcome::Answer(answer.map_or_else(
            |refusal| refusal,
            |pending| Answer::Ok {
                result: pending.into_value(),
            },
        ))
    }

    pub async fn list(self) -> Outcome {
        let answer = self.state(TrustCommand::List).await;
        Outcome::Answer(answer.map_or_else(
            |refusal| refusal,
            |contacts| Answer::Ok {
                result: contacts.into_value(),
            },
        ))
    }
}
