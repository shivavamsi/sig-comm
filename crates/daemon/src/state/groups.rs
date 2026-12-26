//! When Signal is asked who is in a group, and what its answers change. Whether the members it
//! gave may still be relied on is kept only while the daemon runs.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use sig_comm_core::group::{Confirmation, GroupId, GroupKey, GroupRefusal, may_rely_on};
use sig_comm_core::limits::GROUP_ASKING_PAUSE;
use sig_comm_core::link::{AccountId, LinkNumber, Moment};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::reconnect::RequestedDelay;
use sig_comm_core::signal_service::{GroupFailure, GroupState};
use tokio::sync::{oneshot, watch};

use super::{DaemonState, Operation};
use crate::log_files::record;

/// Who waits for the answer to one question.
pub type Asker = oneshot::Sender<Result<GroupState, GroupFailure>>;

/// One question to Signal about one group.
#[derive(Debug)]
pub struct Lookup {
    pub group: GroupId,
    pub ours: AccountId,
    pub key: GroupKey,
    /// The commands of the administrator that this very answer is for.
    askers: Vec<Asker>,
}

#[derive(Debug)]
pub enum GroupCommand {
    /// What is to be asked next, if anything.
    Next(LinkNumber, oneshot::Sender<Option<Lookup>>),
    Looked(LinkNumber, Lookup, Result<GroupState, GroupFailure>),
    /// The connection ended, and with it whatever was asked over it.
    Interrupted,
}

#[derive(Default)]
pub(super) struct Memberships {
    confirmations: BTreeMap<GroupId, Confirmation>,
    /// Approved groups whose members receiving or delivering wants confirmed.
    wanted: BTreeSet<GroupId>,
    /// Those whose members Signal did not give when last asked.
    unconfirmable: BTreeSet<GroupId>,
    /// Commands of the administrator, each with the key to ask with.
    questions: Vec<(GroupId, GroupKey, Asker)>,
    /// The wait Signal asked for.
    delay: Option<RequestedDelay>,
    /// Tells the connection task that there is something to ask.
    changes: watch::Sender<()>,
}

impl Memberships {
    /// Whether the members last confirmed of `group` may be relied on.
    pub(super) fn of(&self, group: GroupId) -> Confirmation {
        self.confirmations.get(&group).copied().unwrap_or_default()
    }

    /// Asks about an approved group, unless it was asked less than `pause` ago.
    pub(super) fn want(&mut self, group: GroupId, now: Moment, pause: Duration) {
        if self.of(group).may_ask(now, pause) && self.wanted.insert(group) {
            self.changes.send_replace(());
        }
    }

    /// Whether Signal did not give the members of `group` when last asked.
    pub(super) fn is_unconfirmable(&self, group: GroupId) -> bool {
        self.unconfirmable.contains(&group)
    }

    /// Whether an answer about `group` is still to come.
    pub(super) fn is_awaited(&self, group: GroupId) -> bool {
        self.wanted.contains(&group) || self.of(group).is_asking()
    }

    /// Asks for the administrator, who is answered through `asker`. No pause applies.
    pub(super) fn ask(&mut self, group: GroupId, key: GroupKey, asker: Asker) {
        self.questions.push((group, key, asker));
        self.changes.send_replace(());
    }

    /// How long Signal still wants to be left alone.
    pub(super) fn asked_to_wait(&self, now: SystemTime) -> Option<Duration> {
        self.delay
            .map(|delay| delay.remaining(now))
            .filter(|left| !left.is_zero())
    }

    /// Takes the members just saved as confirmed, as they are after an approval.
    pub(super) fn approved(&mut self, group: GroupId, now: Moment) {
        let confirmation = self.confirmations.entry(group).or_default();
        confirmation.asking(now);
        confirmation.answered(true);
        self.unconfirmable.remove(&group);
    }

    /// Whether Signal may be asked for a send about to go to `group`: no other request about it
    /// is under way, and Signal did not ask to wait.
    pub(super) fn may_ask_for_send(&self, group: GroupId, moment: Moment) -> bool {
        self.asked_to_wait(moment.now).is_none() && !self.of(group).is_asking()
    }

    /// Takes back what `asking_for_send` noted, when nothing was asked after all.
    pub(super) fn forget_asking(&mut self, group: GroupId) {
        if let Some(confirmation) = self.confirmations.get_mut(&group) {
            confirmation.answered(false);
        }
    }

    /// Takes it that Signal is being asked about `group` for a send.
    pub(super) fn asking_for_send(&mut self, group: GroupId, now: Moment) {
        self.wanted.remove(&group);
        self.confirmations.entry(group).or_default().asking(now);
    }

    /// What was being asked is asked again over the next connection, as something may be held
    /// back for the answer.
    fn interrupted(&mut self) {
        for (&group, confirmation) in &mut self.confirmations {
            if confirmation.is_asking() {
                confirmation.interrupted();
                self.wanted.insert(group);
            }
        }
    }

    pub(super) fn forget(&mut self, group: GroupId) {
        self.confirmations.remove(&group);
        self.wanted.remove(&group);
        self.unconfirmable.remove(&group);
    }

    pub(super) fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }
}

impl DaemonState {
    pub(super) fn handle_group(&mut self, command: GroupCommand) {
        match command {
            GroupCommand::Next(link, reply) => {
                // An asker that nobody answers is told so when its channel closes.
                let _nobody_waits = reply.send(self.next_lookup(link));
            }
            GroupCommand::Looked(link, lookup, answer) => self.looked(link, lookup, &answer),
            GroupCommand::Interrupted => self.memberships.interrupted(),
        }
    }

    fn next_lookup(&mut self, link: LinkNumber) -> Option<Lookup> {
        let now = self.moment();
        let Operation::Running {
            store,
            link: Some(active),
            ..
        } = &self.operation
        else {
            return None;
        };
        if active.number != link || active.is_removed {
            return None;
        }
        let memberships = &mut self.memberships;
        if memberships.asked_to_wait(now.now).is_some() {
            return None;
        }
        memberships
            .questions
            .retain(|(_, _, asker)| !asker.is_closed());
        let (group, key) = if let Some(&(group, key, _)) = memberships.questions.first() {
            (group, key)
        } else {
            memberships
                .wanted
                .retain(|&id| matches!(store.group(link, id), Ok(Some(_))));
            let due = memberships.wanted.iter().copied().find(|&id| {
                memberships
                    .confirmations
                    .get(&id)
                    .is_none_or(|confirmation| confirmation.may_ask(now, GROUP_ASKING_PAUSE))
            })?;
            (due, store.group(link, due).ok()??.key)
        };
        let (asked, others) = std::mem::take(&mut memberships.questions)
            .into_iter()
            .partition::<Vec<_>, _>(|&(other, _, _)| other == group);
        memberships.questions = others;
        memberships.wanted.remove(&group);
        memberships
            .confirmations
            .entry(group)
            .or_default()
            .asking(now);
        Some(Lookup {
            group,
            ours: active.credentials.account,
            key,
            askers: asked.into_iter().map(|(_, _, asker)| asker).collect(),
        })
    }

    /// What Signal said to the question a send asked.
    pub(super) fn checked_for_send(
        &mut self,
        link: LinkNumber,
        group: GroupId,
        ours: AccountId,
        key: GroupKey,
        answer: &Result<GroupState, GroupFailure>,
    ) {
        let lookup = Lookup {
            group,
            ours,
            key,
            askers: Vec::new(),
        };
        self.looked(link, lookup, answer);
    }

    fn looked(
        &mut self,
        link: LinkNumber,
        lookup: Lookup,
        answer: &Result<GroupState, GroupFailure>,
    ) {
        if let &Err(GroupFailure::DelayRequested(length)) = answer {
            let delay = RequestedDelay::starting(self.clock.now(), length);
            self.memberships.delay = Some(delay);
        }
        let group = lookup.group;
        let kept = self.keep_answer(link, group, answer);
        self.memberships
            .confirmations
            .entry(group)
            .or_default()
            .answered(kept == Kept::Confirmed);
        if kept == Kept::ToAskAgain {
            self.memberships.wanted.insert(group);
        }
        if kept == Kept::Confirmed {
            self.memberships.unconfirmable.remove(&group);
        } else {
            self.memberships.unconfirmable.insert(group);
        }
        for asker in lookup.askers {
            let _nobody_waits = asker.send(answer.clone());
        }
        self.delivery_changes.send_replace(());
        // A send may be waiting for this answer, or have been ended by it.
        self.send_changes.send_replace(());
    }

    /// Saves what Signal answered about an approved group, and withdraws what may not be heard
    /// after it.
    fn keep_answer(
        &mut self,
        link: LinkNumber,
        id: GroupId,
        answer: &Result<GroupState, GroupFailure>,
    ) -> Kept {
        let now = self.clock.now();
        let Operation::Running {
            store,
            link: Some(active),
            ..
        } = &mut self.operation
        else {
            return Kept::Nothing;
        };
        if active.number != link {
            return Kept::Nothing;
        }
        let ours = active.credentials.account;
        let Ok(Some(mut group)) = store.group(link, id) else {
            return Kept::Nothing;
        };
        // Once out, only approving the group again lets it back.
        if group.has_left {
            return Kept::Confirmed;
        }
        match answer {
            // Signal does not go back to an earlier revision.
            Ok(state) if state.membership.version < group.membership.version => {
                return Kept::Nothing;
            }
            Ok(state) => match may_rely_on(&state.membership, state.has_ended, ours) {
                Ok(()) => {
                    group.membership = state.membership.clone();
                    group.audience.follow(&group.membership);
                }
                Err(GroupRefusal::Ended | GroupRefusal::NotAMember) => group.has_left = true,
                Err(_) => return Kept::Nothing,
            },
            Err(GroupFailure::NotAMember | GroupFailure::NoSuchGroup) => group.has_left = true,
            Err(GroupFailure::Unreachable | GroupFailure::DelayRequested(_)) => {
                return Kept::ToAskAgain;
            }
            Err(GroupFailure::Refused | GroupFailure::BadAnswer) => return Kept::Nothing,
        }
        if store.save_group(link, ours, &group, now).is_err() {
            return Kept::ToAskAgain;
        }
        if group.has_left {
            record(LogEvent::GroupLeft);
        }
        Kept::Confirmed
    }
}

/// What became of an answer.
#[derive(PartialEq, Eq)]
enum Kept {
    Confirmed,
    ToAskAgain,
    Nothing,
}
