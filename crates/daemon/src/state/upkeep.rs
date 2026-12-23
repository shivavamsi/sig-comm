//! What the state does about the keys others need to write to us: it decides what to make, saves
//! the private halves before anything is uploaded and notes how far it has come.

use std::time::SystemTime;

use sig_comm_core::health::Warning;
use sig_comm_core::key_supply::{KeyCounts, KeyUpload, Needs, UpkeepProgress, is_overdue};
use sig_comm_core::limits::MAXIMUM_TRANSACTION_CHANGES;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::protocol_records::{KeyKind, OurIdentity, ProtocolRecords};
use sig_comm_signal::key_upload;
use sig_comm_store::{LinkChange, Store};
use tokio::sync::oneshot;

use super::{DaemonState, Operation};
use crate::log_files::record;

#[derive(Debug)]
pub enum UpkeepCommand {
    /// What to upload for `identity`, given what Signal holds. Nothing when nothing is needed.
    Plan {
        link: LinkNumber,
        identity: OurIdentity,
        counts: KeyCounts,
        reply: oneshot::Sender<Option<KeyUpload>>,
    },
    /// Signal accepted the upload planned last.
    Uploaded {
        link: LinkNumber,
        identity: OurIdentity,
    },
    /// Signal turned it down, so it is not sent again.
    Refused {
        link: LinkNumber,
        identity: OurIdentity,
    },
}

/// The data could not be read or written.
struct NotSaved;

fn on_records<T, Failure>(
    store: &mut Store,
    link: LinkNumber,
    step: impl FnOnce(&mut LinkChange<'_, '_>) -> Result<T, Failure>,
) -> Result<T, NotSaved> {
    store
        .attempt(link, step)
        .map_err(|_cause| NotSaved)?
        .map_err(|_cause| NotSaved)
}

fn save_progress(
    store: &mut Store,
    link: LinkNumber,
    identity: OurIdentity,
    progress: &UpkeepProgress,
) -> Result<(), NotSaved> {
    on_records(store, link, |records| {
        records.save_upkeep(identity, progress)
    })
}

/// Notes that the keys are sufficient, and removes those that are old enough to go.
fn complete(
    store: &mut Store,
    link: LinkNumber,
    identity: OurIdentity,
    mut progress: UpkeepProgress,
    now: SystemTime,
) -> Result<(), NotSaved> {
    progress.last_done = now;
    save_progress(store, link, identity, &progress)?;
    let outdated = on_records(store, link, |records| {
        key_upload::outdated(records, identity, now)
    })?;
    for removed in outdated.chunks(MAXIMUM_TRANSACTION_CHANGES) {
        on_records(store, link, |records| {
            removed.iter().try_for_each(|&key| records.remove(key))
        })?;
    }
    Ok(())
}

/// Saved keys that Signal is not yet known to have are offered again. Otherwise new ones are made
/// for what has run low or grown old.
fn plan(
    store: &mut Store,
    link: LinkNumber,
    linked_at: SystemTime,
    identity: OurIdentity,
    counts: KeyCounts,
    now: SystemTime,
) -> Result<Option<KeyUpload>, NotSaved> {
    let mut progress = store
        .upkeep(link, identity)
        .map_err(|_cause| NotSaved)?
        .unwrap_or_else(|| UpkeepProgress::linked_at(linked_at));
    if let Some(pending) = progress.pending.take() {
        let upload = on_records(store, link, |records| {
            key_upload::rebuild(records, identity, &pending)
        })?;
        if let Some(upload) = upload.filter(|upload| *upload != KeyUpload::default()) {
            return Ok(Some(upload));
        }
    }
    let needs = Needs::of(counts, progress.signed_made, now);
    if needs.is_empty() {
        complete(store, link, identity, progress, now)?;
        return Ok(None);
    }
    let made = on_records(store, link, |records| {
        key_upload::generate(records, identity, needs, &mut progress, now)
    })?;
    for saved in made.records.chunks(MAXIMUM_TRANSACTION_CHANGES) {
        on_records(store, link, |records| {
            saved
                .iter()
                .try_for_each(|(key, content)| records.save(*key, content))
        })?;
    }
    progress.pending = Some(made.numbers);
    save_progress(store, link, identity, &progress)?;
    Ok(Some(made.upload))
}

fn uploaded(
    store: &mut Store,
    link: LinkNumber,
    identity: OurIdentity,
    now: SystemTime,
) -> Result<(), NotSaved> {
    let Some(mut progress) = store.upkeep(link, identity).map_err(|_cause| NotSaved)? else {
        return Ok(());
    };
    let Some(pending) = progress.pending.take() else {
        return Ok(());
    };
    if let Some(number) = pending.signed {
        let made = on_records(store, link, |records| {
            key_upload::made_at(records, identity, KeyKind::Signed)
        })?;
        if let Some(&(_, at)) = made.iter().find(|(held, _)| *held == number) {
            progress.signed_made = at;
        }
    }
    complete(store, link, identity, progress, now)
}

fn refused(store: &mut Store, link: LinkNumber, identity: OurIdentity) -> Result<(), NotSaved> {
    let Some(mut progress) = store.upkeep(link, identity).map_err(|_cause| NotSaved)? else {
        return Ok(());
    };
    progress.pending = None;
    save_progress(store, link, identity, &progress)
}

impl DaemonState {
    /// The data and link time of `link`, while it is the one being served.
    fn serving(&mut self, link: LinkNumber) -> Option<(&mut Store, SystemTime)> {
        match &mut self.operation {
            Operation::Running {
                store,
                link: Some(active),
                ..
            } if active.number == link && !active.is_removed => Some((store, active.linked_at)),
            _ => None,
        }
    }

    pub(super) fn handle_upkeep(&mut self, command: UpkeepCommand) {
        let now = self.clock.now();
        let saved = match command {
            UpkeepCommand::Plan {
                link,
                identity,
                counts,
                reply,
            } => {
                let planned = self
                    .serving(link)
                    .map(|(store, linked_at)| plan(store, link, linked_at, identity, counts, now));
                let (upload, saved) = match planned {
                    Some(Ok(upload)) => (upload, Ok(())),
                    Some(Err(not_saved)) => (None, Err(not_saved)),
                    None => (None, Ok(())),
                };
                let _nobody_waits = reply.send(upload);
                saved
            }
            UpkeepCommand::Uploaded { link, identity } => self
                .serving(link)
                .map_or(Ok(()), |(store, _)| uploaded(store, link, identity, now)),
            UpkeepCommand::Refused { link, identity } => self
                .serving(link)
                .map_or(Ok(()), |(store, _)| refused(store, link, identity)),
        };
        if let Err(NotSaved) = saved {
            record(LogEvent::KeyUpkeepNotSaved);
        }
    }

    /// Set once the keys of either identity have not been seen to for two weeks.
    pub(super) fn upkeep_warning(&self) -> Option<Warning> {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return None;
        };
        let now = self.clock.now();
        let is_behind = OurIdentity::ALL.into_iter().any(|identity| {
            // What cannot be read counts as not done since the link.
            let progress = store.upkeep(link.number, identity).ok().flatten();
            let done = progress.map_or(link.linked_at, |progress| progress.last_done);
            is_overdue(done, now)
        });
        is_behind.then_some(Warning::KeyUpkeepOverdue)
    }
}
