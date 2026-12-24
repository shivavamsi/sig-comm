//! What status and apps are told about the service: its facts, its warnings and each app's own
//! use. It names no contact and holds no content.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use sig_comm_contract::notification::{BlockedReason, Connection, Health};
use sig_comm_contract::status::{
    Facts, OwnUse, Problem, QueueUse, ReadinessReport, StatusReport, Storage, Totals,
};
use sig_comm_core::health::{Warning, is_long_disconnected, is_storage_nearly_full};
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::limits::DATA_RESERVE_BYTES;
use sig_comm_core::link::AccountId;
use sig_comm_core::name::Name;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::run_history::{Exit, Run, RunHistory};

use super::{DaemonState, Operation, SessionKey};

/// What an app is told of when it changes. Counts alone are no news.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Condition {
    ready: bool,
    is_connected: bool,
    blocked_chats: BTreeMap<String, BlockedReason>,
    warnings: Vec<String>,
}

impl Condition {
    pub(crate) fn of(health: &Health) -> Self {
        Self {
            ready: health.ready,
            is_connected: health.connection == Connection::Connected,
            blocked_chats: health.blocked_chats.clone(),
            warnings: health.warnings.clone(),
        }
    }
}

fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

impl DaemonState {
    /// Adds this run to the history, once the data can be read.
    pub(super) fn record_start(&mut self) {
        if self.history.is_some() {
            return;
        }
        let Operation::Running { store, .. } = &mut self.operation else {
            return;
        };
        let mut history = store.run_history().unwrap_or_else(|_unreadable| {
            // One earlier run of unknown end, and a count that is unknown for a day.
            let earlier = Run {
                started: self.started_at,
                stopped: None,
            };
            RunHistory::restored(vec![earlier], Some(self.started_at))
        });
        history.start(self.started_at);
        // What cannot be saved now is saved with the stop, or the run shows as unknown.
        let _kept_in_memory = store.save_run_history(&history);
        self.history = Some(history);
    }

    /// Records that this run ends as asked.
    pub(super) fn record_stop(&mut self) {
        let now = self.clock.now();
        let (Some(history), Operation::Running { store, .. }) =
            (&mut self.history, &mut self.operation)
        else {
            return;
        };
        history.stop(now);
        let _left_unknown = store.save_run_history(history);
    }

    pub(super) fn note_connection(&mut self, connection: Connection) {
        let was_connected = self.connection == Connection::Connected;
        let is_connected = connection == Connection::Connected;
        if is_connected != was_connected {
            self.connected_since = self.clock.now();
            self.lost_at = (!is_connected).then(|| self.clock.awake());
        }
        self.connection = connection;
    }

    /// Every warning in force now.
    fn active_warnings(&self) -> Vec<Warning> {
        let is_linked = matches!(
            &self.operation,
            Operation::Running { link: Some(link), .. } if !link.is_removed
        );
        let awake = self.clock.awake();
        let is_cut_off = is_linked
            && self
                .lost_at
                .is_some_and(|lost| is_long_disconnected(lost, awake));
        self.warnings
            .active()
            .chain(self.upkeep_warning())
            .chain(self.send_warning())
            .chain(is_cut_off.then_some(Warning::Disconnected))
            .chain(self.warnings.release_warning(self.clock.now()))
            .chain(self.storage_warning())
            .collect()
    }

    fn storage(&self) -> Option<Storage> {
        let Operation::Running {
            settings, store, ..
        } = &self.operation
        else {
            return None;
        };
        Some(Storage {
            used_bytes: store.used_bytes().ok()?,
            budget_bytes: settings.data_budget_bytes(),
            reserve_bytes: DATA_RESERVE_BYTES,
        })
    }

    fn storage_warning(&self) -> Option<Warning> {
        let storage = self.storage()?;
        let room = storage.budget_bytes.saturating_sub(storage.reserve_bytes);
        is_storage_nearly_full(storage.used_bytes, room).then_some(Warning::StorageNearlyFull)
    }

    fn connection_shown(&self) -> Connection {
        if self.readiness().is_ready() {
            self.connection
        } else {
            Connection::Blocked
        }
    }

    /// The names under which apps know what is wrong.
    fn warning_names(&self) -> Vec<String> {
        let readiness = self.readiness();
        let faults = readiness.reasons().iter().map(BlockReason::warning_name);
        faults
            .chain(self.active_warnings().into_iter().map(Warning::name))
            .map(str::to_owned)
            .collect()
    }

    /// What an upgrade is told about the daemon it has started.
    pub(super) fn readiness_report(&self) -> ReadinessReport {
        let readiness = self.readiness();
        ReadinessReport {
            version: sig_comm_core::VERSION.to_owned(),
            blocked: readiness
                .reasons()
                .iter()
                .map(|reason| reason.warning_name().to_owned())
                .collect(),
        }
    }

    /// What `user_id` is told by `status`.
    pub(super) fn report_for(&self, user_id: u32) -> StatusReport {
        let readiness = self.readiness();
        StatusReport {
            ready: readiness.is_ready(),
            blocked: readiness
                .reasons()
                .iter()
                .map(|reason| Problem {
                    reason: reason.description(),
                    next_step: reason.next_step().to_owned(),
                })
                .collect(),
            warnings: self
                .active_warnings()
                .into_iter()
                .map(|warning| warning.description().to_owned())
                .collect(),
            facts: self.facts_for(user_id),
        }
    }

    fn facts_for(&self, user_id: u32) -> Facts {
        let now = self.clock.now();
        let history = self.history.as_ref();
        let own: Vec<_> = self
            .directory
            .borrow()
            .apps_of(user_id)
            .map(|app| app.name.clone())
            .collect();
        Facts {
            connection: Some(self.connection_shown()),
            connection_since_ms: Some(milliseconds(self.connected_since)),
            daemon_version: sig_comm_core::VERSION.to_owned(),
            libsignal_version: sig_comm_signal::LIBSIGNAL_VERSION.to_owned(),
            libsignal_released_ms: milliseconds(sig_comm_signal::release::LIBSIGNAL.published()),
            started_ms: Some(milliseconds(self.started_at)),
            previous_exit: history.map(|history| {
                history
                    .previous_exit()
                    .map_or("none", Exit::name)
                    .to_owned()
            }),
            restarts_in_last_day: history.and_then(|history| history.restarts_in_last_day(now)),
            own: own
                .into_iter()
                .map(|app| OwnUse {
                    queue: self.queue_use(Some(&app), None),
                    app: app.to_string(),
                })
                .collect(),
            totals: (user_id == ROOT_USER).then(|| self.totals()),
        }
    }

    fn totals(&self) -> Totals {
        let apps = self
            .directory
            .borrow()
            .apps
            .iter()
            .map(|app| app.name.clone())
            .collect::<Vec<_>>();
        let pending_senders = match &self.operation {
            Operation::Running {
                store,
                link: Some(link),
                ..
            } => store
                .pending_senders(link.number)
                .ok()
                .and_then(|senders| u64::try_from(senders.len()).ok()),
            _ => None,
        };
        Totals {
            queue: self.queue_use(None, None),
            apps: apps
                .into_iter()
                .map(|app| (app.to_string(), self.queue_use(Some(&app), None)))
                .collect(),
            storage: self.storage(),
            pending_senders,
        }
    }

    /// The use of `app`, or of all, narrowed to `chat` for a connection that has only that one.
    /// Nothing when it cannot be read.
    fn queue_use(&self, app: Option<&Name>, chat: Option<AccountId>) -> Option<QueueUse> {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &self.operation
        else {
            return None;
        };
        let number = link.number;
        let is_mine = |owner: &Name, of: AccountId| {
            app.is_none_or(|app| app == owner) && chat.is_none_or(|only| only == of)
        };
        let mine: BTreeSet<_> = self
            .routes
            .assignments
            .iter()
            .filter(|assignment| is_mine(&assignment.app, assignment.chat))
            .map(|assignment| assignment.id)
            .collect();
        let mut waiting = store.waiting_sizes(number).ok()?;
        if app.is_some() {
            waiting.retain(|text| text.assignment.is_some_and(|id| mine.contains(&id)));
        }
        let oldest_age_ms = match waiting.iter().map(|text| text.sequence).min() {
            Some(first) => store
                .received_at(number, first)
                .ok()?
                .map(|at| self.clock.now().duration_since(at).unwrap_or_default())
                .and_then(|age| u64::try_from(age.as_millis()).ok()),
            None => None,
        };
        let mut parts = store.unfinished_parts(number).ok()?;
        let mut results = store.waiting_results(number).ok()?;
        if let Some(app) = app {
            // A result and a send stay with the scope that asked, whoever has the chat now.
            let scope = self.routes.binding(app).map(|binding| &binding.scope);
            results
                .retain(|(of, about)| Some(of) == scope && chat.is_none_or(|only| only == *about));
            let sends: BTreeSet<_> = store
                .app_sends(number)
                .ok()?
                .into_iter()
                .filter(|(_, of)| Some(of) == scope)
                .map(|(send, _)| send)
                .collect();
            parts.retain(|part| {
                sends.contains(&part.send.id) && chat.is_none_or(|only| only == part.send.chat)
            });
        }
        let discards = match app {
            Some(app) => store.app_discards(app),
            None => store.discards(),
        };
        Some(QueueUse {
            waiting_events: u64::try_from(waiting.len() + results.len()).ok()?,
            waiting_bytes: waiting.iter().map(|text| text.bytes).sum(),
            unfinished_parts: u64::try_from(parts.len()).ok()?,
            oldest_age_ms,
            discarded: discards
                .ok()?
                .into_iter()
                .map(|discard| (discard.reason.name().to_owned(), discard.count))
                .collect(),
            recovery_failures: store.repair_failures(app).ok()?,
            blocked_chats: u64::try_from(self.blocked_chats(is_mine).len()).ok()?,
        })
    }

    /// What the app is told about the service and about its own chats.
    pub(super) fn health_of(&self, session: &SessionKey) -> Health {
        let chat = session.chat.map(|(chat, _)| chat);
        // What cannot be read shows as nothing waiting; the warnings say what is wrong.
        let used = self.queue_use(Some(&session.app), chat).unwrap_or_default();
        Health {
            ready: self.readiness().is_ready(),
            connection: self.connection_shown(),
            daemon_version: sig_comm_core::VERSION.to_owned(),
            libsignal_version: sig_comm_signal::LIBSIGNAL_VERSION.to_owned(),
            waiting_events: used.waiting_events,
            waiting_bytes: used.waiting_bytes,
            unfinished_parts: used.unfinished_parts,
            oldest_age_ms: used.oldest_age_ms,
            blocked_chats: self.blocked_chats_of(session),
            discarded: used.discarded,
            recovery_failures: used.recovery_failures,
            warnings: self.warning_names(),
        }
    }

    /// The blocked chats among those `session` may use.
    fn blocked_chats_of(&self, session: &SessionKey) -> BTreeMap<String, BlockedReason> {
        let chat = session.chat.map(|(chat, _)| chat);
        self.blocked_chats(|owner, of| *owner == session.app && chat.is_none_or(|only| only == of))
    }

    pub(super) fn condition(&self, session: &SessionKey) -> Condition {
        Condition {
            ready: self.readiness().is_ready(),
            is_connected: self.connection_shown() == Connection::Connected,
            blocked_chats: self.blocked_chats_of(session),
            warnings: self.warning_names(),
        }
    }
}
