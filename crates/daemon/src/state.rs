//! Everything the state thread owns: the settings in force, the data and the warnings.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::notification::Connection;
use sig_comm_contract::reload::{Removal, RemovedApp};
use sig_comm_contract::status::{ReadinessReport, StatusReport};
use sig_comm_core::account::Credentials;
use sig_comm_core::assignment::{Occasion, Routes};
use sig_comm_core::client_request::ScopeId;
use sig_comm_core::clock::{Clock, ClockWatch, Passage, Stopwatch};
use sig_comm_core::fair_turns::Turns;
use sig_comm_core::health::{DiskEncryption, Warnings};
use sig_comm_core::host::HostSystem;
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::{UNKNOWN_SENDER_CHECK_WINDOW, UNKNOWN_SENDER_CHECKS};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use sig_comm_core::pending::RollingAllowance;
use sig_comm_core::readiness::{BlockReason, Readiness};
use sig_comm_core::reconnect::RequestedDelay;
use sig_comm_core::run_history::RunHistory;
use sig_comm_core::send_state::SendId;
use sig_comm_core::settings::Settings;
use sig_comm_core::signal_service::Envelope;
use sig_comm_core::trust::IDENTITY_BYTES;
use sig_comm_platform::private_files::{
    PrivateFileError, effective_user_id, prepare_private_folder, verify_private_files,
};
use sig_comm_store::{LinkRecord, OpenError, Store, StoreError};
use tokio::sync::{oneshot, watch};

use crate::held_start;
use crate::log_files::record;
use crate::settings_file;
use crate::state_thread::Worker;

mod accepting;
mod apps;
mod delivering;
mod groups;
mod health_reporting;
mod linking;
mod receiving;
mod sending;
mod trust;
mod upkeep;

pub use apps::{Admitted, AppCommand, Directory, Reloaded, SessionKey, Welcome};
pub use groups::{Asker, GroupCommand, Lookup};
pub use health_reporting::Condition;
pub use linking::{AttemptId, Begun, LinkCommand, LinkDenial};
pub use receiving::Verdict;
pub use sending::{GroupCheck, SendCommand, SendStep, check_send_accounts};
pub use trust::{GroupProposal, Subject, TrustCommand, TrustDenial, Verification};
pub use upkeep::UpkeepCommand;

#[derive(Debug)]
pub enum StateCommand {
    /// What the administrator is told by `status`.
    Status(oneshot::Sender<StatusReport>),
    /// What the caller with this user ID is told.
    StatusFor(u32, oneshot::Sender<StatusReport>),
    /// Records that the daemon stops as asked, and answers once it has.
    Stopping(oneshot::Sender<()>),
    /// Reads the settings again. The apps given are the ones the administrator has accepted to
    /// remove with what waits for them.
    Reload(
        Vec<RemovedApp>,
        oneshot::Sender<Result<Reloaded, BlockReason>>,
    ),
    /// One attempt in spite of the verification Signal asks for. Answers whether it was held.
    AllowAttempt(oneshot::Sender<bool>),
    /// Ends the sends that a change took back and Signal has not answered for. Answers how many
    /// were stopped and which may have been taken, or nothing when that could not be recorded.
    Abandon(Vec<SendId>, oneshot::Sender<Option<(u64, Vec<SendId>)>>),
    DiskEncryption(DiskEncryption),
    MayConnect(oneshot::Sender<ConnectPermission>),
    SignalAskedToWait(Duration),
    /// The time Signal gave when a connection opened.
    SignalTime(SystemTime),
    TimePassed(Passage),
    VersionExpired,
    /// Signal no longer accepts the device of this link.
    DeviceRemoved(LinkNumber),
    Link(LinkCommand),
    Trust(TrustCommand),
    Upkeep(UpkeepCommand),
    Send(SendCommand),
    Group(GroupCommand),
    App(AppCommand),
    /// A message Signal delivered over the connection of this link.
    Incoming {
        link: LinkNumber,
        envelope: Envelope,
        /// When it reached this computer, by the computer's own clock.
        arrived: SystemTime,
        reply: oneshot::Sender<Verdict>,
    },
    /// Messages wait for room until no more can be taken in, or no longer do.
    ReceivingPaused(bool),
    /// Asks only for a sign that the state thread still takes commands.
    Heartbeat,
    /// What an upgrade asks of the daemon it has started.
    Readiness(oneshot::Sender<ReadinessReport>),
    /// Ends the wait an upgrade asked for. Answers whether traffic may start.
    EnableTraffic(oneshot::Sender<bool>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectPermission {
    Now(Credentials, LinkNumber),
    After(Duration),
    /// Something else has to change first. Ask again later.
    NotYet,
}

/// Data is open exactly while settings are in force.
enum Operation {
    Blocked(BlockReason),
    Running {
        settings: Settings,
        store: Store,
        link: Option<LinkRecord>,
    },
}

/// It shows nothing of the settings or the data.
impl fmt::Debug for DaemonState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DaemonState")
            .finish_non_exhaustive()
    }
}

pub struct DaemonState {
    layout: Layout,
    /// Whether an upgrade has asked the daemon to wait.
    is_held: bool,
    host: Arc<dyn HostSystem>,
    clock: Arc<dyn Clock>,
    operation: Operation,
    warnings: Warnings,
    clock_watch: ClockWatch,
    requested_delay: Option<RequestedDelay>,
    /// The wait Signal asked for before another request about keys.
    requested_key_delay: Option<RequestedDelay>,
    /// Laps from the last look at both clocks.
    since_looked: Stopwatch,
    /// What Signal last said the time was, and what this computer's clocks read then. Nothing
    /// until it has said since this daemon started.
    told_time: Option<(SystemTime, Stopwatch)>,
    is_version_expired: bool,
    attempts: linking::Attempts,
    /// The keys under which Signal signs the certificates of sealed senders.
    trust_roots: Vec<[u8; IDENTITY_BYTES]>,
    stranger_checks: RollingAllowance,
    unsaved_denials: Vec<trust::Denial>,
    /// Sends a change is waiting for, once for each change. Their results wait with it, so that
    /// none is taken over before the change has said what became of it.
    awaited_by_change: Vec<SendId>,
    /// Tells the connection task to ask again which link to serve.
    link_changes: watch::Sender<()>,
    /// Tells the connection task that something was queued.
    send_changes: watch::Sender<()>,
    /// Tells app connections that something new may be owed to them.
    delivery_changes: watch::Sender<()>,
    /// The socket owns the strong reference, so closing it also stops new deliveries.
    listeners: Vec<std::sync::Weak<SessionKey>>,
    /// Accounts whose devices Signal has to list before the next attempt.
    devices_to_look_up: Vec<AccountId>,
    /// The link for which our own other devices have been looked up, and nothing has shown the
    /// list to be wrong since.
    own_devices_known: Option<LinkNumber>,
    /// Set when what came of a send could not be saved, so that the next step waits.
    has_unsaved_sending: bool,
    /// The chat timer version the part with Signal carries, which its copy has to carry too.
    submitted_timer_version: u32,
    /// Whose attempt was last, so that no app's queue holds back another's.
    turns: Turns<Option<ScopeId>>,
    /// The routes in force, as saved.
    routes: Routes,
    /// The apps whose accounts could be verified.
    admitted: Vec<Name>,
    /// Each configured app's account name.
    account_names: Vec<(Name, String)>,
    directory: watch::Sender<Arc<apps::Directory>>,
    /// Apps with a message waiting at Signal for want of room.
    held_apps: BTreeSet<Name>,
    /// How often each app has been told to take none of its owner's texts.
    own_disabled: BTreeMap<Name, u64>,
    connection: Connection,
    /// Since when the connection has been there, or been gone.
    connected_since: SystemTime,
    /// The awake time at which it was last lost. Nothing while connected.
    lost_at: Option<Duration>,
    started_at: SystemTime,
    /// The daemon's runs, this one among them. Nothing while the data cannot be read.
    history: Option<RunHistory>,
    /// What senders are still to be asked to send again, the oldest first. Their allowances
    /// bound it.
    resend_requests: VecDeque<sending::ResendRequest>,
    /// What is known of the approved groups' members, and what still has to be asked.
    memberships: groups::Memberships,
    /// The attempt at a part to a group that is under way.
    group_attempt: Option<sending::GroupAttempt>,
}

impl DaemonState {
    /// Changes each time there is a group to ask Signal about.
    #[must_use]
    pub fn group_changes(&self) -> watch::Receiver<()> {
        self.memberships.changes()
    }
}

impl DaemonState {
    /// Loads the settings and opens the data. A fault leaves the daemon blocked, not stopped.
    #[must_use]
    pub fn start(
        layout: Layout,
        host: Arc<dyn HostSystem>,
        clock: Arc<dyn Clock>,
        warnings: Warnings,
        trust_roots: Vec<[u8; IDENTITY_BYTES]>,
    ) -> Self {
        // Looked at before anything else is, so that no restart during an upgrade starts traffic.
        let is_held = held_start::is_marked(&layout.hold_marker());
        let clock_watch = ClockWatch::new(None, clock.now());
        let (started_at, awake) = (clock.now(), clock.awake());
        let mut state = Self {
            layout,
            is_held,
            host,
            clock,
            operation: Operation::Blocked(BlockReason::SettingsMissing),
            warnings,
            clock_watch,
            requested_delay: None,
            requested_key_delay: None,
            since_looked: Stopwatch::started(started_at, awake),
            told_time: None,
            is_version_expired: false,
            attempts: linking::Attempts::default(),
            trust_roots,
            stranger_checks: RollingAllowance::new(
                UNKNOWN_SENDER_CHECKS,
                UNKNOWN_SENDER_CHECK_WINDOW,
            ),
            unsaved_denials: Vec::new(),
            awaited_by_change: Vec::new(),
            link_changes: watch::Sender::new(()),
            send_changes: watch::Sender::new(()),
            delivery_changes: watch::Sender::new(()),
            listeners: Vec::new(),
            devices_to_look_up: Vec::new(),
            own_devices_known: None,
            has_unsaved_sending: false,
            submitted_timer_version: 0,
            turns: Turns::default(),
            routes: Routes::default(),
            admitted: Vec::new(),
            account_names: Vec::new(),
            directory: watch::Sender::default(),
            held_apps: BTreeSet::new(),
            own_disabled: BTreeMap::new(),
            connection: Connection::Waiting,
            connected_since: started_at,
            lost_at: Some(awake),
            started_at,
            history: None,
            resend_requests: VecDeque::new(),
            memberships: groups::Memberships::default(),
            group_attempt: None,
        };
        if let Err(reason) = state.load_and_apply(Occasion::Start, &[]) {
            record(LogEvent::Blocked(reason.code()));
            // Whoever an earlier run let in stays out until settings are in force again.
            state.admit_to_run_folder();
        }
        state.record_start();
        // A send may have ended as the last run did, or as this one began.
        state.conclude_app_sends();
        state
    }

    #[must_use]
    pub const fn settings(&self) -> Option<&Settings> {
        match &self.operation {
            Operation::Running { settings, .. } => Some(settings),
            Operation::Blocked(_) => None,
        }
    }

    /// # Errors
    /// Keeps everything in force as it was when any part of the new settings cannot be applied.
    pub fn reload(&mut self, accepted: &[RemovedApp]) -> Result<Reloaded, BlockReason> {
        let mut outcome = self.load_and_apply(Occasion::Reload, accepted);
        self.save_denials();
        // A reload may be what first opens the data.
        self.record_start();
        // Asked once all else is done, as one more thing the administrator may allow.
        if self.is_held_for_verification() {
            outcome = outcome.map(|done| match done {
                Reloaded::Done(withdrawn) => Reloaded::Challenged(withdrawn),
                other => other,
            });
        }
        if let Ok(Reloaded::Done(withdrawn) | Reloaded::Challenged(withdrawn)) = &outcome {
            self.awaited_by_change.extend(&withdrawn.awaited);
        }
        match &outcome {
            Ok(Reloaded::Done(_) | Reloaded::Challenged(_)) => record(LogEvent::Reloaded),
            // Nothing happened yet: the administrator is being asked.
            Ok(Reloaded::Unconfirmed(_)) => {}
            Err(reason) => record(LogEvent::ReloadRefused(reason.code())),
        }
        outcome
    }

    /// Changes each time the link to serve may have changed.
    #[must_use]
    pub fn link_changes(&self) -> watch::Receiver<()> {
        self.link_changes.subscribe()
    }

    /// Changes each time something is queued to be sent.
    #[must_use]
    pub fn send_changes(&self) -> watch::Receiver<()> {
        self.send_changes.subscribe()
    }

    /// Changes whenever something new may be owed to an app.
    #[must_use]
    pub fn delivery_changes(&self) -> watch::Receiver<()> {
        self.delivery_changes.subscribe()
    }

    #[must_use]
    pub fn readiness(&self) -> Readiness {
        let fault = match &self.operation {
            Operation::Blocked(reason) => Some(reason.clone()),
            Operation::Running { link: None, .. } => Some(BlockReason::NotLinked),
            Operation::Running {
                link: Some(link), ..
            } => link.is_removed.then_some(BlockReason::DeviceRemoved),
        };
        let expired = self
            .is_version_expired
            .then_some(BlockReason::SignalVersionExpired);
        let unsaved = (!self.unsaved_denials.is_empty()).then_some(BlockReason::DenialUnsaved);
        let held = self.is_held.then_some(BlockReason::UpgradeHeld);
        fault
            .into_iter()
            .chain(expired)
            .chain(unsaved)
            .chain(held)
            .collect()
    }

    /// Ends the wait once the administrator's marker is gone, whatever asked for it.
    fn enable_traffic(&mut self) -> bool {
        let is_marked = held_start::is_marked(&self.layout.hold_marker());
        self.is_held &= is_marked;
        !is_marked
    }

    /// The report the administrator gets.
    #[must_use]
    pub fn report(&self) -> StatusReport {
        self.report_for(ROOT_USER)
    }

    fn load_and_apply(
        &mut self,
        occasion: Occasion,
        accepted: &[RemovedApp],
    ) -> Result<Reloaded, BlockReason> {
        let outcome = settings_file::load(&self.layout.settings_file(), self.host.as_ref())
            .and_then(|settings| self.apply(settings, occasion, accepted));
        // While nothing is in force, status explains the latest attempt.
        if let (Err(latest), Operation::Blocked(reason)) = (&outcome, &mut self.operation) {
            reason.clone_from(latest);
        }
        outcome
    }

    /// Nothing changes unless the whole of `settings` can be applied.
    fn apply(
        &mut self,
        settings: Settings,
        occasion: Occasion,
        accepted: &[RemovedApp],
    ) -> Result<Reloaded, BlockReason> {
        let is_accepted = |removed: &[RemovedApp]| removed.is_empty() || removed == accepted;
        let unconfirmed = |apps| Ok(Reloaded::Unconfirmed(Removal { apps }));
        let now = self.signal_now();
        let retired;
        let planned = match &mut self.operation {
            Operation::Running {
                settings: in_force,
                store,
                link,
            } => {
                let host = self.host.as_ref();
                let planned =
                    apps::plan_routes(host, &settings, store, link.as_ref(), occasion, now)?;
                if !is_accepted(&planned.removed) {
                    return unconfirmed(planned.removed);
                }
                let previous = store.budget();
                store
                    .set_budget(settings.data_budget_bytes())
                    .map_err(budget_refusal)?;
                // Saved before the settings change, so that a refusal leaves them as they were.
                if let Some(active) = link
                    && let Err(refused) =
                        apps::keep_routes(store, active.number, &planned.plan.routes)
                {
                    // The budget that was just in force is taken again.
                    let _restored = store.set_budget(previous);
                    return Err(refused);
                }
                // Gone before the new setting is in force, so that no later one brings them back.
                let routes = &planned.plan.routes;
                let now = self.clock.now();
                let link = link.as_ref();
                retired = apps::retire_own_messages(store, link, &settings, routes, now)
                    .inspect_err(|_refused| {
                        let _restored = store.set_budget(previous);
                    })?;
                *in_force = settings;
                planned
            }
            Operation::Blocked(_) => {
                let budget = settings.data_budget_bytes();
                let mut store = open_store(&self.layout.data_folder(), budget)?;
                self.recall_connection(&store)?;
                // A relink that was interrupted finishes before anything is served.
                store
                    .retire_earlier_links()
                    .map_err(|_cause| BlockReason::DataUnavailable)?;
                let link = store.link().map_err(|_cause| BlockReason::DataDamaged)?;
                // A stop between a change of trust and what follows it leaves messages that no
                // app may see, and a stop during an attempt leaves its answer lost.
                if let Some(active) = &link {
                    let ours = active.credentials.account;
                    store
                        .settle_interrupted(active.number)
                        .and_then(|()| {
                            store.withdraw_untrusted(active.number, ours, self.clock.now())
                        })
                        .map_err(|_cause| BlockReason::DataUnavailable)?;
                }
                let host = self.host.as_ref();
                let planned =
                    apps::plan_routes(host, &settings, &store, link.as_ref(), occasion, now)?;
                if !is_accepted(&planned.removed) {
                    return unconfirmed(planned.removed);
                }
                let (link_now, routes) = (link.as_ref(), &planned.plan.routes);
                let now = self.clock.now();
                retired = apps::retire_own_messages(&mut store, link_now, &settings, routes, now)?;
                self.operation = Operation::Running {
                    settings,
                    store,
                    link,
                };
                planned
            }
        };
        let mut withdrawn = self.install_routes(planned)?;
        withdrawn.discarded_messages = withdrawn.discarded_messages.saturating_add(retired);
        Ok(Reloaded::Done(withdrawn))
    }

    /// Takes up the delay and the trusted time that were saved.
    fn recall_connection(&mut self, store: &Store) -> Result<(), BlockReason> {
        let damaged = |_cause: StoreError| BlockReason::DataDamaged;
        self.requested_delay = store.requested_delay().map_err(damaged)?;
        self.requested_key_delay = store.requested_key_delay().map_err(damaged)?;
        let latest_trusted = store.latest_trusted_time().map_err(damaged)?;
        // Doubt outlives a restart and a reload: only Signal ends it.
        let is_doubted =
            !self.clock_watch.is_certain() || store.is_clock_doubted().map_err(damaged)?;
        self.clock_watch = ClockWatch::new(latest_trusted, self.clock.now());
        if is_doubted {
            self.clock_watch.doubt();
        }
        self.note_clock(true);
        Ok(())
    }

    fn connect_permission(&mut self) -> ConnectPermission {
        self.expire_sends();
        let Operation::Running {
            link: Some(link), ..
        } = &self.operation
        else {
            return ConnectPermission::NotYet;
        };
        // While a new device is being registered, nothing more may arrive for the old link.
        if self.is_version_expired || link.is_removed || self.attempts.is_registering() {
            return ConnectPermission::NotYet;
        }
        let now = ConnectPermission::Now(link.credentials.clone(), link.number);
        let Some(delay) = self.requested_delay else {
            return now;
        };
        let remaining = delay.remaining(self.clock.now());
        if remaining.is_zero() {
            self.keep_delay(None);
            now
        } else {
            ConnectPermission::After(remaining)
        }
    }

    fn note_removal(&mut self, removed: LinkNumber) {
        let Operation::Running {
            store,
            link: Some(link),
            ..
        } = &mut self.operation
        else {
            return;
        };
        if link.number != removed || link.is_removed {
            return;
        }
        // Should saving fail, this run still stays away, and the next one is refused again.
        let _kept_in_memory = store.mark_removed(removed);
        link.is_removed = true;
        record(LogEvent::DeviceRemoved);
        self.link_changes.send_replace(());
    }

    fn keep_delay(&mut self, delay: Option<RequestedDelay>) {
        self.requested_delay = delay;
        if let Operation::Running { store, .. } = &mut self.operation {
            // Should saving fail, the delay still holds until the daemon stops.
            let _kept_in_memory = store.save_requested_delay(delay);
        }
    }

    fn compare_clock(&mut self, signal_time: SystemTime) {
        let was_certain = self.clock_watch.is_certain();
        let now = self.clock.now();
        self.clock_watch.compare_with_signal(signal_time, now);
        self.since_looked = Stopwatch::started(now, self.clock.awake());
        self.told_time = Some((signal_time, self.since_looked));
        self.note_clock(was_certain);
        if let Operation::Running { store, .. } = &mut self.operation
            && self.clock_watch.is_certain()
        {
            // The next connection saves it again, should this fail.
            let _saved_later = store.save_latest_trusted_time(now);
        }
    }

    fn note_passage(&mut self, passage: Passage) {
        let was_certain = self.clock_watch.is_certain();
        self.clock_watch.observe(passage);
        self.note_clock(was_certain);
    }

    /// The time it is by Signal's clock, which its timestamps go by.
    ///
    /// shortcut: until Signal has told the time since the start, this computer's clock is taken,
    /// so a clock that is off then moves what counts as sent before a change by as much.
    fn signal_now(&self) -> SystemTime {
        let now = self.clock.now();
        self.told_time
            .and_then(|(signal, since)| signal.checked_add(since.elapsed(now, self.clock.awake())))
            .unwrap_or(now)
    }

    /// Whether the time of day can be gone by. The clock is looked at again here, since a jump may
    /// not have been reported yet.
    fn is_clock_certain(&mut self) -> bool {
        let passage = self.since_looked.lap(self.clock.now(), self.clock.awake());
        // Only forward: over hours, ordinary corrections add up backward too.
        if matches!(passage, Passage::Slept(_)) {
            self.note_passage(passage);
        }
        self.clock_watch.is_certain()
    }

    /// Whether work that goes by the time of day and cannot be undone may run. The time also has
    /// to have agreed with Signal.
    fn is_time_confirmed(&mut self) -> bool {
        self.is_clock_certain() && self.told_time.is_some()
    }

    /// A store that has failed takes nothing more, so it is closed until a reload opens it anew.
    fn close_failed_store(&mut self) {
        if matches!(&self.operation, Operation::Running { store, .. } if store.has_failed()) {
            let reason = BlockReason::DataUnavailable;
            record(LogEvent::Blocked(reason.code()));
            self.operation = Operation::Blocked(reason);
            self.link_changes.send_replace(());
            self.forget_routes();
        }
    }

    fn note_clock(&mut self, was_certain: bool) {
        let is_certain = self.clock_watch.is_certain();
        self.warnings.record_clock(is_certain);
        if is_certain != was_certain {
            record(if is_certain {
                LogEvent::ClockTrusted
            } else {
                LogEvent::ClockDoubted
            });
            if let Operation::Running { store, .. } = &mut self.operation {
                // Should saving fail, the doubt still holds until the daemon stops.
                let _kept_in_memory = store.save_clock_doubt(!is_certain);
            }
        }
    }
}

impl Worker for DaemonState {
    type Command = StateCommand;

    fn handle(&mut self, command: StateCommand) {
        match command {
            StateCommand::Status(reply) => {
                let _nobody_waits = reply.send(self.report());
            }
            StateCommand::StatusFor(user_id, reply) => {
                let _nobody_waits = reply.send(self.report_for(user_id));
            }
            StateCommand::Stopping(reply) => {
                self.record_stop();
                let _nobody_waits = reply.send(());
            }
            StateCommand::Reload(accepted, reply) => {
                let outcome = self.reload(&accepted);
                let _nobody_waits = reply.send(outcome);
            }
            StateCommand::AllowAttempt(reply) => {
                let _nobody_waits = reply.send(self.allow_attempt());
            }
            StateCommand::Abandon(sends, reply) => {
                let _nobody_waits = reply.send(self.abandon_sends(&sends));
            }
            StateCommand::DiskEncryption(answer) => {
                record(LogEvent::DiskEncryptionChecked(answer));
                self.warnings.record_disk_encryption(answer);
            }
            StateCommand::MayConnect(reply) => {
                let _nobody_waits = reply.send(self.connect_permission());
            }
            StateCommand::SignalAskedToWait(length) => {
                let delay = RequestedDelay::starting(self.clock.now(), length);
                self.keep_delay(Some(delay));
            }
            StateCommand::SignalTime(time) => self.compare_clock(time),
            StateCommand::TimePassed(passage) => self.note_passage(passage),
            StateCommand::VersionExpired => {
                self.is_version_expired = true;
                record(LogEvent::Blocked(BlockReason::SignalVersionExpired.code()));
            }
            StateCommand::DeviceRemoved(link) => self.note_removal(link),
            StateCommand::Link(command) => self.handle_link(command),
            StateCommand::Trust(command) => self.handle_trust(command),
            StateCommand::Upkeep(command) => self.handle_upkeep(command),
            StateCommand::Send(command) => self.handle_send(command),
            StateCommand::Group(command) => self.handle_group(command),
            StateCommand::App(command) => self.handle_app(command),
            StateCommand::Incoming {
                link,
                envelope,
                arrived,
                reply,
            } => {
                // With nobody waiting the message is dropped unacknowledged.
                let _nobody_waits = reply.send(self.receive(link, envelope, arrived));
            }
            StateCommand::ReceivingPaused(is_paused) => self.note_receiving(is_paused),
            // Counted as a move by the queue. The clocks are looked at too, so that what they
            // drift by over days is never added up into a jump.
            StateCommand::Heartbeat => {
                let _certain = self.is_clock_certain();
                return;
            }
            StateCommand::Readiness(reply) => {
                let _nobody_waits = reply.send(self.readiness_report());
            }
            StateCommand::EnableTraffic(reply) => {
                let _nobody_waits = reply.send(self.enable_traffic());
            }
        }
        // Whatever ended a send, the app that asked for it is owed the result.
        self.conclude_app_sends();
        self.close_failed_store();
    }
}

fn open_store(folder: &Path, budget: u64) -> Result<Store, BlockReason> {
    let owner = effective_user_id();
    prepare_private_folder(folder, owner)
        .and_then(|()| verify_private_files(folder, owner, &sig_comm_store::file_names()))
        .map_err(folder_refusal)?;
    Store::open(folder, budget).map_err(open_refusal)
}

const fn folder_refusal(error: PrivateFileError) -> BlockReason {
    match error {
        PrivateFileError::Link | PrivateFileError::NotAFile | PrivateFileError::UnexpectedFile => {
            BlockReason::DataUnexpectedFile
        }
        PrivateFileError::NotAFolder
        | PrivateFileError::WrongOwner
        | PrivateFileError::WrongPermissions => BlockReason::DataUnprotected,
        PrivateFileError::Unavailable => BlockReason::DataUnavailable,
    }
}

const fn open_refusal(error: OpenError) -> BlockReason {
    match error {
        OpenError::UnexpectedFile => BlockReason::DataUnexpectedFile,
        OpenError::Damaged => BlockReason::DataDamaged,
        OpenError::NewerVersion => BlockReason::DataNewer,
        OpenError::BudgetTooSmall => BlockReason::DataBudgetTooSmall,
        OpenError::Locked | OpenError::Unavailable => BlockReason::DataUnavailable,
    }
}

fn budget_refusal(error: StoreError) -> BlockReason {
    match error {
        StoreError::BudgetTooSmall => BlockReason::DataBudgetTooSmall,
        _ => BlockReason::DataUnavailable,
    }
}
