//! What the state allows one linking attempt to do, step by step.

use std::time::Duration;

use sig_comm_core::account::NewLink;
use sig_comm_core::link::{LinkAttempt, LinkRefusal, LinkStage, Moment, RetirementSummary};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::readiness::BlockReason;
use sig_comm_store::Store;
use tokio::sync::oneshot;

use super::{DaemonState, Operation};
use crate::log_files::record;

/// Tells one attempt from the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptId(u64);

#[derive(Debug)]
pub struct Begun {
    pub attempt: AttemptId,
    /// What a new link would retire, when there is a link already.
    pub retirement: Option<RetirementSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkDenial {
    Busy,
    Blocked(BlockReason),
    Expired,
    CountsChanged,
    /// The data could not be read or written.
    Unavailable,
}

type Reply<Done> = oneshot::Sender<Result<Done, LinkDenial>>;

#[derive(Debug)]
pub enum LinkCommand {
    Begin(Reply<Begun>),
    AcceptRetirement(AttemptId, Reply<()>),
    Remaining(AttemptId, Reply<Duration>),
    /// A phone answered. The reply is what the new link would retire now.
    Scanned(AttemptId, Reply<Option<RetirementSummary>>),
    AcceptAccount(AttemptId, Reply<()>),
    Activate(AttemptId, Box<NewLink>, Reply<()>),
    End(AttemptId),
}

/// The one attempt there may be, held only in memory.
#[derive(Debug, Default)]
pub(super) struct Attempts {
    latest: u64,
    current: Option<(AttemptId, LinkAttempt)>,
}

impl Attempts {
    pub(super) fn is_registering(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|(_, attempt)| attempt.stage() == LinkStage::Registering)
    }

    fn of(&mut self, wanted: AttemptId) -> Result<&mut LinkAttempt, LinkDenial> {
        self.current
            .as_mut()
            .filter(|(id, _)| *id == wanted)
            .map(|(_, attempt)| attempt)
            .ok_or(LinkDenial::Expired)
    }
}

fn denial(refusal: LinkRefusal) -> LinkDenial {
    match refusal {
        LinkRefusal::CountsChanged => LinkDenial::CountsChanged,
        LinkRefusal::Expired | LinkRefusal::OutOfOrder => LinkDenial::Expired,
    }
}

fn summary(store: &Store) -> Result<Option<RetirementSummary>, LinkDenial> {
    store
        .retirement_summary()
        .map_err(|_cause| LinkDenial::Unavailable)
}

impl DaemonState {
    pub(super) fn handle_link(&mut self, command: LinkCommand) {
        // A reply that nobody waits for any more is dropped.
        match command {
            LinkCommand::Begin(reply) => {
                let _nobody_waits = reply.send(self.begin_link());
            }
            LinkCommand::AcceptRetirement(id, reply) => {
                let _nobody_waits = reply.send(self.accept_retirement(id));
            }
            LinkCommand::Remaining(id, reply) => {
                let _nobody_waits = reply.send(self.time_left(id));
            }
            LinkCommand::Scanned(id, reply) => {
                let _nobody_waits = reply.send(self.note_scan(id));
            }
            LinkCommand::AcceptAccount(id, reply) => {
                let _nobody_waits = reply.send(self.accept_account(id));
            }
            LinkCommand::Activate(id, new, reply) => {
                let _nobody_waits = reply.send(self.activate(id, &new));
            }
            LinkCommand::End(id) => self.end_link(id),
        }
    }

    pub(super) fn moment(&self) -> Moment {
        Moment {
            now: self.clock.now(),
            awake: self.clock.awake(),
        }
    }

    fn store(&self) -> Result<&Store, LinkDenial> {
        match &self.operation {
            Operation::Running { store, .. } => Ok(store),
            Operation::Blocked(reason) => Err(LinkDenial::Blocked(reason.clone())),
        }
    }

    fn begin_link(&mut self) -> Result<Begun, LinkDenial> {
        if self.is_version_expired {
            return Err(LinkDenial::Blocked(BlockReason::SignalVersionExpired));
        }
        let at = self.moment();
        let retirement = summary(self.store()?)?;
        let in_progress = self.attempts.current.as_ref();
        if in_progress.is_some_and(|(_, attempt)| !attempt.can_be_replaced(at)) {
            return Err(LinkDenial::Busy);
        }
        self.attempts.latest = self.attempts.latest.saturating_add(1);
        let attempt = AttemptId(self.attempts.latest);
        self.attempts.current = Some((attempt, LinkAttempt::begin(retirement, at)));
        record(LogEvent::LinkStarted);
        Ok(Begun {
            attempt,
            retirement,
        })
    }

    fn accept_retirement(&mut self, id: AttemptId) -> Result<(), LinkDenial> {
        let at = self.moment();
        let current = summary(self.store()?)?.unwrap_or_default();
        self.attempts
            .of(id)?
            .accept_retirement(current, at)
            .map_err(denial)
    }

    fn time_left(&mut self, id: AttemptId) -> Result<Duration, LinkDenial> {
        let at = self.moment();
        let remaining = self.attempts.of(id)?.remaining(at);
        if remaining.is_zero() {
            Err(LinkDenial::Expired)
        } else {
            Ok(remaining)
        }
    }

    fn note_scan(&mut self, id: AttemptId) -> Result<Option<RetirementSummary>, LinkDenial> {
        let at = self.moment();
        let current = summary(self.store()?)?;
        self.attempts.of(id)?.scanned(current, at).map_err(denial)?;
        Ok(current)
    }

    fn accept_account(&mut self, id: AttemptId) -> Result<(), LinkDenial> {
        let at = self.moment();
        let current = summary(self.store()?)?;
        self.attempts
            .of(id)?
            .accept_account(current, at)
            .map_err(denial)?;
        // The old link's connection is let go before the new device exists.
        self.link_changes.send_replace(());
        Ok(())
    }

    fn activate(&mut self, id: AttemptId, new: &NewLink) -> Result<(), LinkDenial> {
        let outcome = self.put_in_force(id, new);
        // Whether or not it worked, the connection task may go on.
        self.link_changes.send_replace(());
        outcome
    }

    fn put_in_force(&mut self, id: AttemptId, new: &NewLink) -> Result<(), LinkDenial> {
        let current = summary(self.store()?)?;
        self.attempts.of(id)?.activate(current).map_err(denial)?;
        let linked_at = self.clock.now();
        let Operation::Running { store, link, .. } = &mut self.operation else {
            return Err(LinkDenial::Unavailable);
        };
        let activated = store.activate(new, linked_at);
        // Read back, because retiring can fail after the new link is in force.
        *link = store.link().map_err(|_cause| LinkDenial::Unavailable)?;
        let is_in_force = link
            .as_ref()
            .is_some_and(|link| link.credentials == new.credentials);
        if activated.is_err() && !is_in_force {
            return Err(LinkDenial::Unavailable);
        }
        record(LogEvent::Linked);
        // The apps get new scopes, and no chat of the earlier link stays theirs.
        self.renew_routes();
        Ok(())
    }

    fn end_link(&mut self, id: AttemptId) {
        if self.attempts.of(id).is_err() {
            return;
        }
        let was_holding = self.attempts.is_registering();
        self.attempts.current = None;
        if was_holding {
            self.link_changes.send_replace(());
        }
    }
}
