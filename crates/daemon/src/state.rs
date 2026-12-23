//! Everything the state thread owns: the settings in force, the data and the warnings.

use std::collections::VecDeque;
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sig_comm_contract::status::{Problem, StatusReport};
use sig_comm_core::account::Credentials;
use sig_comm_core::clock::{Clock, ClockWatch, Passage, Stopwatch};
use sig_comm_core::health::{DiskEncryption, Warnings};
use sig_comm_core::host::HostSystem;
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::{UNKNOWN_SENDER_CHECK_WINDOW, UNKNOWN_SENDER_CHECKS};
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::pending::RollingAllowance;
use sig_comm_core::readiness::{BlockReason, Readiness};
use sig_comm_core::reconnect::RequestedDelay;
use sig_comm_core::settings::Settings;
use sig_comm_core::signal_service::Envelope;
use sig_comm_core::trust::IDENTITY_BYTES;
use sig_comm_platform::private_files::{
    PrivateFileError, effective_user_id, prepare_private_folder, verify_private_files,
};
use sig_comm_store::{LinkRecord, OpenError, Store, StoreError};
use tokio::sync::{oneshot, watch};

use crate::log_files::record;
use crate::settings_file;
use crate::state_thread::Worker;

mod linking;
mod receiving;
mod sending;
mod trust;
mod upkeep;

pub use linking::{AttemptId, Begun, LinkCommand, LinkDenial};
pub use receiving::Verdict;
pub use sending::{SendCommand, SendStep};
pub use trust::{Subject, TrustCommand, TrustDenial, Verification};
pub use upkeep::UpkeepCommand;

#[derive(Debug)]
pub enum StateCommand {
    Status(oneshot::Sender<StatusReport>),
    Reload(oneshot::Sender<Result<(), BlockReason>>),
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
    host: Arc<dyn HostSystem>,
    clock: Arc<dyn Clock>,
    operation: Operation,
    warnings: Warnings,
    clock_watch: ClockWatch,
    requested_delay: Option<RequestedDelay>,
    /// The wait Signal asked for before another request about keys.
    requested_key_delay: Option<RequestedDelay>,
    /// Laps from the last comparison with Signal. None until there has been one.
    since_compared: Option<Stopwatch>,
    is_version_expired: bool,
    attempts: linking::Attempts,
    /// The keys under which Signal signs the certificates of sealed senders.
    trust_roots: Vec<[u8; IDENTITY_BYTES]>,
    stranger_checks: RollingAllowance,
    unsaved_denials: Vec<trust::Denial>,
    /// Tells the connection task to ask again which link to serve.
    link_changes: watch::Sender<()>,
    /// Tells the connection task that something was queued.
    send_changes: watch::Sender<()>,
    /// Accounts whose devices Signal has to list before the next attempt.
    devices_to_look_up: Vec<AccountId>,
    /// The link for which our own other devices have been looked up, and nothing has shown the
    /// list to be wrong since.
    own_devices_known: Option<LinkNumber>,
    /// Set when what came of a send could not be saved, so that the next step waits.
    has_unsaved_sending: bool,
    /// The chat timer version the part with Signal carries, which its copy has to carry too.
    submitted_timer_version: u32,
    /// What contacts are still to be asked to send again, the oldest first. Their allowances
    /// bound it.
    resend_requests: VecDeque<sending::ResendRequest>,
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
        let clock_watch = ClockWatch::new(None, clock.now());
        let mut state = Self {
            layout,
            host,
            clock,
            operation: Operation::Blocked(BlockReason::SettingsMissing),
            warnings,
            clock_watch,
            requested_delay: None,
            requested_key_delay: None,
            since_compared: None,
            is_version_expired: false,
            attempts: linking::Attempts::default(),
            trust_roots,
            stranger_checks: RollingAllowance::new(
                UNKNOWN_SENDER_CHECKS,
                UNKNOWN_SENDER_CHECK_WINDOW,
            ),
            unsaved_denials: Vec::new(),
            link_changes: watch::Sender::new(()),
            send_changes: watch::Sender::new(()),
            devices_to_look_up: Vec::new(),
            own_devices_known: None,
            has_unsaved_sending: false,
            submitted_timer_version: 0,
            resend_requests: VecDeque::new(),
        };
        if let Err(reason) = state.load_and_apply() {
            record(LogEvent::Blocked(reason.code()));
        }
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
    pub fn reload(&mut self) -> Result<(), BlockReason> {
        let outcome = self.load_and_apply();
        self.save_denials();
        record(match &outcome {
            Ok(()) => LogEvent::Reloaded,
            Err(reason) => LogEvent::ReloadRefused(reason.code()),
        });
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
        fault.into_iter().chain(expired).chain(unsaved).collect()
    }

    #[must_use]
    pub fn report(&self) -> StatusReport {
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
                .warnings
                .active()
                .chain(self.upkeep_warning())
                .chain(self.send_warning())
                .map(|warning| warning.description().to_owned())
                .collect(),
        }
    }

    fn load_and_apply(&mut self) -> Result<(), BlockReason> {
        let outcome = settings_file::load(&self.layout.settings_file(), self.host.as_ref())
            .and_then(|settings| self.apply(settings));
        // While nothing is in force, status explains the latest attempt.
        if let (Err(latest), Operation::Blocked(reason)) = (&outcome, &mut self.operation) {
            reason.clone_from(latest);
        }
        outcome
    }

    fn apply(&mut self, settings: Settings) -> Result<(), BlockReason> {
        match &mut self.operation {
            Operation::Running {
                settings: in_force,
                store,
                ..
            } => {
                store
                    .set_budget(settings.data_budget_bytes())
                    .map_err(budget_refusal)?;
                *in_force = settings;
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
                self.operation = Operation::Running {
                    settings,
                    store,
                    link,
                };
            }
        }
        Ok(())
    }

    /// Takes up the delay and the trusted time that were saved.
    fn recall_connection(&mut self, store: &Store) -> Result<(), BlockReason> {
        let damaged = |_cause: StoreError| BlockReason::DataDamaged;
        self.requested_delay = store.requested_delay().map_err(damaged)?;
        self.requested_key_delay = store.requested_key_delay().map_err(damaged)?;
        let latest_trusted = store.latest_trusted_time().map_err(damaged)?;
        self.clock_watch = ClockWatch::new(latest_trusted, self.clock.now());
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
        self.since_compared = Some(Stopwatch::started(now, self.clock.awake()));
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

    /// Whether work that goes by the time of day and cannot be undone may run. The time has to
    /// have agreed with Signal, and the clock is looked at again here, since a jump may not have
    /// been reported yet.
    fn is_time_confirmed(&mut self) -> bool {
        let (now, awake) = (self.clock.now(), self.clock.awake());
        let Some(since_compared) = &mut self.since_compared else {
            return false;
        };
        // Only forward: over hours, ordinary corrections add up backward too.
        let passage = since_compared.lap(now, awake);
        if matches!(passage, Passage::Slept(_)) {
            self.note_passage(passage);
        }
        self.clock_watch.is_certain()
    }

    /// A store that has failed takes nothing more, so it is closed until a reload opens it anew.
    fn close_failed_store(&mut self) {
        if matches!(&self.operation, Operation::Running { store, .. } if store.has_failed()) {
            let reason = BlockReason::DataUnavailable;
            record(LogEvent::Blocked(reason.code()));
            self.operation = Operation::Blocked(reason);
            self.link_changes.send_replace(());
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
            StateCommand::Reload(reply) => {
                let outcome = self.reload();
                let _nobody_waits = reply.send(outcome);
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
        }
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
