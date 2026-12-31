//! The trust commands. Each asks the state, then Signal, shows the administrator what was found
//! and, once confirmed, asks both again before anything is saved. A group's members come over the
//! daemon's connection, which the state asks for them.

use std::sync::Arc;

use sig_comm_contract::control::{Answer, Details};
use sig_comm_contract::trust::{GroupEntry, PendingCheck, SafetyCheck, Verified};
use sig_comm_core::group::{GroupId, GroupRefusal};
use sig_comm_core::limits::{GROUP_QUESTION_TIME_LIMIT, IDENTITY_LOOKUP_TIME_LIMIT};
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::{GroupFailure, GroupState, IdentityFailure, SignalService};
use sig_comm_core::trust::{ApprovalRefusal, Identity};
use sig_comm_signal::identity::safety_number;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use crate::control_socket::{Outcome, refused, stopping_refusal};
use crate::handover;
use crate::serve::ask_state;
use crate::state::{GroupProposal, StateCommand, Subject, TrustCommand, TrustDenial};
use crate::state_thread::StateQueue;

/// A safety number compares two accounts, and there is only one here.
fn own_account() -> Answer {
    refused(
        "That is your own account. There is no safety number to compare.",
        "Nothing needs to be done.",
    )
}

/// Neither an unknown name nor an account ID says whether a contact or a group member was meant.
const CHECK_BOTH_LISTS: &str =
    "Check `sudo sig-comm list-contacts` and `sudo sig-comm list-groups`.";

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
            ("No contact or group has that name.", CHECK_BOTH_LISTS)
        }
        TrustDenial::Group(refusal) => return group_refusal(refusal),
        TrustDenial::IsContact(name) => {
            return refused(
                "That account ID is a contact's.",
                &format!("Run `sudo sig-comm verify {name}`."),
            );
        }
        TrustDenial::NotSuspended => ("That account is not suspended.", CHECK_BOTH_LISTS),
        TrustDenial::MemberSuspended(by) => {
            return refused(
                "A member's identity changed and is not verified.",
                &format!("Run `sudo sig-comm verify {by}`, then run this again."),
            );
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
            "The contact, the group or the link changed meanwhile. Nothing was changed.",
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

fn group_refusal(refusal: GroupRefusal) -> Answer {
    let (reason, next_step) = match refusal {
        GroupRefusal::NotPending => (
            "No message from that group has arrived from a contact or your phone.",
            "Have one of them write in it, then check `sudo sig-comm pending`.",
        ),
        GroupRefusal::NameInUse => ("That name is already used.", "Choose another name."),
        GroupRefusal::TooManyGroups => (
            "There are already 20 groups.",
            "Remove one with `sudo sig-comm untrust`.",
        ),
        GroupRefusal::NotAMember => (
            "This account is not a member of that group.",
            "Join it on your phone, then run the command again.",
        ),
        GroupRefusal::TooManyMembers => (
            "The group has more than 100 members.",
            "Such a group cannot be approved.",
        ),
        GroupRefusal::Ended => ("The group has ended.", "It cannot be approved."),
    };
    refused(reason, next_step)
}

fn group_lookup_refusal(failure: GroupFailure) -> Answer {
    match failure {
        GroupFailure::Unreachable => refused(
            "Signal could not be reached.",
            "Check the network, then run the command again.",
        ),
        GroupFailure::DelayRequested(length) => refused(
            &format!(
                "Signal asked to wait {} seconds before it is asked about groups again.",
                length.as_secs()
            ),
            "Run the command again after that.",
        ),
        GroupFailure::NotAMember => group_refusal(GroupRefusal::NotAMember),
        GroupFailure::NoSuchGroup => refused(
            "Signal knows no group with that ID.",
            "Check the ID against `sudo sig-comm pending`.",
        ),
        GroupFailure::Refused => refused(
            "Signal refused to say who is in the group.",
            "Try again later. Upgrade sig-comm if it goes on.",
        ),
        GroupFailure::BadAnswer => refused(
            "Signal's answer cannot be read.",
            "Try again later. Upgrade sig-comm if it goes on.",
        ),
    }
}

fn membership_changed() -> Answer {
    refused(
        "The members changed while they were shown. Nothing was changed.",
        "Run the command again.",
    )
}

fn answer_with(result: Result<Details, Answer>) -> Answer {
    result.map_or_else(|refusal| refusal, |result| Answer::Ok { result })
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

fn account_of(account_id: &str) -> Result<AccountId, Answer> {
    AccountId::as_written(account_id).ok_or_else(|| {
        refused(
            "That is not an account ID as `pending` shows it.",
            "Copy the account ID from `sudo sig-comm pending`.",
        )
    })
}

fn name_of(text: &str) -> Result<Name, Answer> {
    Name::parse(text).ok_or_else(|| {
        refused(
            "A name is 1 to 32 lowercase letters, digits, hyphens or underscores.",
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

    pub async fn inspect(self, account_id: &str) -> Outcome {
        Outcome::Answer(answer_with(
            self.inspected(account_id)
                .await
                .map(PendingCheck::into_value),
        ))
    }

    async fn inspected(mut self, account_id: &str) -> Result<PendingCheck, Answer> {
        let account = account_of(account_id)?;
        // Refused before Signal is asked about anyone who does not wait.
        let (subject, _) = self
            .state(|reply| TrustCommand::ProposeInspection(account, reply))
            .await?;
        if account == subject.ours {
            return Ok(PendingCheck {
                account_id: account.to_string(),
                safety_number: None,
                is_this_account: true,
                phone_number: None,
            });
        }
        let identity = self.identity(account).await?;
        // A sender who stopped waiting meanwhile gets no number, and a new link's keys count.
        let (current, phone_number) = self
            .state(|reply| TrustCommand::ProposeInspection(account, reply))
            .await?;
        Ok(PendingCheck {
            account_id: account.to_string(),
            safety_number: Some(number_of(&current, identity)?),
            is_this_account: false,
            phone_number: phone_number.map(|number| number.as_str().to_owned()),
        })
    }

    pub async fn approve(self, account_id: &str, alias: &str) -> Outcome {
        settled(self.proposed_approval(account_id, alias).await)
    }

    async fn proposed_approval(mut self, account_id: &str, alias: &str) -> Result<Outcome, Answer> {
        let account = account_of(account_id)?;
        let name = name_of(alias)?;
        let proposed = name.clone();
        let subject = self
            .state(|reply| TrustCommand::ProposeApproval(account, proposed, reply))
            .await?;
        // Our own identity is at hand, and belongs to the link that was shown.
        let is_this_account = account == subject.ours;
        let shown = if is_this_account {
            subject.our_identity
        } else {
            self.identity(account).await?
        };
        let check = SafetyCheck {
            alias: name.to_string(),
            account_id: account.to_string(),
            safety_number: (!is_this_account)
                .then(|| number_of(&subject, shown))
                .transpose()?,
            is_suspended: subject.is_suspended,
            is_this_account,
        };
        Ok(Outcome::confirm(check.into_value(), move || async move {
            let current = if is_this_account {
                Ok(shown)
            } else {
                self.identity(account).await
            };
            match current {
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

    /// Who is in the group now, as Signal tells it over the daemon's connection.
    async fn members(&mut self, proposal: &GroupProposal) -> Result<GroupState, Answer> {
        let (asker, answer) = oneshot::channel();
        let question = TrustCommand::AskGroup(proposal.group, proposal.key, asker);
        self.queue
            .submit(StateCommand::Trust(question))
            .map_err(|_full| {
                refused(
                    "The daemon is busy.",
                    "Try again in a moment. Nothing was changed.",
                )
            })?;
        let answered = tokio::select! {
            answered = timeout(GROUP_QUESTION_TIME_LIMIT, answer) => answered,
            _ = self.stopping.wait_for(|&is_stopping| is_stopping) => {
                return Err(stopping_refusal());
            }
        };
        // Not answered in time, or the connection it was asked over ended.
        let unanswered = || {
            refused(
                "Signal did not say who is in the group.",
                "Run the command again once `sig-comm status` shows a connection.",
            )
        };
        let state = answered
            .map_err(|_not_in_time| unanswered())?
            .map_err(|_dropped| unanswered())?
            .map_err(group_lookup_refusal)?;
        if state.has_ended {
            return Err(group_refusal(GroupRefusal::Ended));
        }
        Ok(state)
    }

    pub async fn trust_group(self, group_id: &str, alias: &str) -> Outcome {
        settled(self.proposed_group(group_id, alias).await)
    }

    async fn proposed_group(mut self, group_id: &str, alias: &str) -> Result<Outcome, Answer> {
        let id = GroupId::as_written(group_id).ok_or_else(|| {
            refused(
                "That is not a group ID as `pending` shows it.",
                "Copy the group ID from `sudo sig-comm pending`.",
            )
        })?;
        let name = name_of(alias)?;
        let proposal = self
            .state(|reply| TrustCommand::ProposeGroup(id, name, reply))
            .await?;
        let shown = self.members(&proposal).await?;
        let (asked, membership) = (proposal.clone(), shown.membership.clone());
        let check = self
            .state(|reply| TrustCommand::ShowGroup(asked, membership, shown.title, reply))
            .await?;
        let shown = shown.membership;
        Ok(Outcome::confirm(check.into_value(), move || async move {
            let approved = match self.members(&proposal).await {
                Ok(current) if current.membership == shown => {
                    self.state(|reply| TrustCommand::ApproveGroup(proposal, shown, reply))
                        .await
                }
                Ok(_) => Err(membership_changed()),
                Err(refusal) => Err(refusal),
            };
            answer_with(approved.map(GroupEntry::into_value))
        }))
    }

    pub async fn confirm_group(self, alias: &str) -> Outcome {
        settled(self.proposed_audience(alias).await)
    }

    async fn proposed_audience(mut self, alias: &str) -> Result<Outcome, Answer> {
        let name = name_of(alias)?;
        let proposal = self
            .state(|reply| TrustCommand::ProposeConfirmation(name, reply))
            .await?;
        let shown = self.members(&proposal).await?.membership;
        let (asked, membership) = (proposal.clone(), shown.clone());
        let check = self
            .state(|reply| TrustCommand::ShowAudience(asked, membership, reply))
            .await?;
        Ok(Outcome::confirm(check.into_value(), move || async move {
            let approved = match self.members(&proposal).await {
                Ok(current) if current.membership == shown => {
                    self.state(|reply| TrustCommand::ConfirmAudience(proposal, shown, reply))
                        .await
                }
                Ok(_) => Err(membership_changed()),
                Err(refusal) => Err(refusal),
            };
            answer_with(approved.map(GroupEntry::into_value))
        }))
    }

    /// `alias` is a contact's name, or the account ID of a suspended group member.
    pub async fn verify(self, alias: &str) -> Outcome {
        match AccountId::as_written(alias) {
            Some(account) => settled(self.proposed_member_verification(account).await),
            None => settled(self.proposed_verification(alias).await),
        }
    }

    async fn proposed_member_verification(mut self, account: AccountId) -> Result<Outcome, Answer> {
        let subject = self
            .state(|reply| TrustCommand::ProposeMemberVerification(account, reply))
            .await?;
        let shown = self.identity(account).await?;
        let safety_number = number_of(&subject, shown)?;
        let check = SafetyCheck {
            alias: account.to_string(),
            account_id: account.to_string(),
            safety_number: Some(safety_number.clone()),
            is_suspended: true,
            is_this_account: false,
        };
        Ok(Outcome::confirm(check.into_value(), move || async move {
            let resumed = match self.identity(account).await {
                Ok(current) if current == shown => self
                    .state(|reply| TrustCommand::VerifyMember(subject, shown, reply))
                    .await
                    .map(|()| Verified {
                        alias: account.to_string(),
                        safety_number,
                        has_resumed: true,
                    }),
                Ok(_) => Err(changed_while_shown()),
                Err(refusal) => Err(refusal),
            };
            answer_with(resumed.map(Verified::into_value))
        }))
    }

    async fn proposed_verification(mut self, alias: &str) -> Result<Outcome, Answer> {
        let name = name_of(alias)?;
        let proposed = name.clone();
        let verification = self
            .state(|reply| TrustCommand::ProposeVerification(proposed, reply))
            .await?;
        let subject = verification.subject;
        if subject.account == subject.ours {
            return Err(own_account());
        }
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
            safety_number: Some(safety_number.clone()),
            is_suspended,
            is_this_account: false,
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
