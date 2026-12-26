//! The running daemon: it owns its folder, answers the administrator and keeps watch.

use std::fmt;
use std::fs;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::reload::{OneAttempt, Withdrawal};
use sig_comm_contract::status::{ReadinessReport, StatusReport};
use sig_comm_core::clock::Clock;
use sig_comm_core::health::{DISK_ENCRYPTION_CHECK_INTERVAL, Warnings};
use sig_comm_core::host::HostSystem;
use sig_comm_core::layout::Layout;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::progress::PROGRESS_INTERVAL;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::SignalService;
use sig_comm_platform::private_files::{effective_user_id, prepare_private_folder};
use tokio::net::UnixListener;
use tokio::sync::{oneshot, watch};

use crate::app_socket::{APP_SOCKET_MODE, AppLimits, Refusals, Shared, serve_apps};
use crate::connection_task::keep_connected;
use crate::control_socket::{
    ControlHandler, ControlLimits, Outcome, bind_control_socket, bind_socket, refused,
    serve_control,
};
use crate::handover;
use crate::held_start;
use crate::instance_lock::{InstanceLock, LockError};
use crate::link_session;
use crate::log_files::record;
pub use crate::state::StateCommand;
use crate::state::{DaemonState, Reloaded};
use crate::state_thread::{StateQueue, WeakStateQueue};
use crate::status_socket::serve_status;
use crate::trust_commands::TrustCommands;
use crate::watchdog;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartError {
    RunFolder,
    AlreadyRunning,
    Socket,
    Thread,
}

impl fmt::Display for StartError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::RunFolder => {
                "the run folder is missing, or others can use it; it needs mode 0700 and the \
                 daemon's account as owner"
            }
            Self::AlreadyRunning => "another daemon is using the folder",
            Self::Socket => "a socket cannot be created",
            Self::Thread => "the state thread cannot be started",
        })
    }
}

impl std::error::Error for StartError {}

/// What the apps and `status` callers are served on.
struct Sockets {
    apps: UnixListener,
    status: UnixListener,
}

fn bind_served(layout: &Layout) -> Result<Sockets, StartError> {
    let bind = |path: std::path::PathBuf| {
        bind_socket(&path, APP_SOCKET_MODE).map_err(|_cause| StartError::Socket)
    };
    Ok(Sockets {
        apps: bind(layout.app_socket())?,
        status: bind(layout.status_socket())?,
    })
}

/// What a held daemon still has to open.
struct Hold {
    layout: Layout,
    release: oneshot::Sender<Sockets>,
}

/// Answers the administrator's commands from the state thread.
pub struct DaemonHandler<Signal> {
    queue: StateQueue<StateCommand>,
    signal: Arc<Signal>,
    stopping: watch::Receiver<bool>,
    /// There while an upgrade has the daemon wait.
    hold: Mutex<Option<Hold>>,
}

impl<Signal> fmt::Debug for DaemonHandler<Signal> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DaemonHandler")
            .finish_non_exhaustive()
    }
}

/// Puts a question to the state without waiting for room in its queue.
pub(crate) async fn ask_state<Reply: Send>(
    queue: &StateQueue<StateCommand>,
    command: impl FnOnce(oneshot::Sender<Reply>) -> StateCommand + Send,
) -> Result<Reply, Answer> {
    let (sender, receiver) = oneshot::channel();
    queue.submit(command(sender)).map_err(|_full| {
        refused(
            "The daemon is busy.",
            "Try again in a moment. Nothing was changed.",
        )
    })?;
    receiver.await.map_err(|_dropped| {
        refused(
            "The daemon is stopping.",
            "Check the status once it has started again.",
        )
    })
}

async fn reload_answer(
    queue: &StateQueue<StateCommand>,
    outcome: Result<Reloaded, BlockReason>,
) -> Answer {
    match outcome {
        Ok(Reloaded::Done(withdrawn) | Reloaded::Challenged(withdrawn)) => {
            handover::answer(handover::finish(queue, withdrawn).await)
        }
        // Only reached once the administrator has accepted something else than this.
        Ok(Reloaded::Unconfirmed(_)) => refused(
            "What would be discarded changed meanwhile. Nothing was changed.",
            "Run the command again.",
        ),
        Err(reason) => refused(&reason.description(), reason.next_step()),
    }
}

/// Reloads, first asking about the waiting events that it would discard.
async fn reload(queue: &StateQueue<StateCommand>) -> Outcome {
    let asked = ask_state(queue, |reply| StateCommand::Reload(Vec::new(), reply)).await;
    match asked {
        Ok(Ok(Reloaded::Unconfirmed(removal))) => {
            let queue = queue.clone();
            let details = removal.clone().into_value();
            Outcome::confirm(details, move || async move {
                let apply = |reply| StateCommand::Reload(removal.apps, reply);
                match ask_state(&queue, apply).await {
                    Ok(outcome) => reload_answer(&queue, outcome).await,
                    Err(refusal) => refusal,
                }
            })
        }
        Ok(Ok(Reloaded::Challenged(withdrawn))) => {
            let withdrawn = handover::finish(queue, withdrawn).await;
            one_attempt(queue.clone(), withdrawn)
        }
        Ok(outcome) => Outcome::Answer(reload_answer(queue, outcome).await),
        Err(refusal) => Outcome::Answer(refusal),
    }
}

/// Asks whether to attempt one send in spite of the verification Signal asks for.
fn one_attempt(queue: StateQueue<StateCommand>, withdrawn: Withdrawal) -> Outcome {
    let details = OneAttempt {
        one_attempt: true,
        withdrawn,
    }
    .into_value();
    Outcome::confirm(details, move || async move {
        match ask_state(&queue, StateCommand::AllowAttempt).await {
            Ok(true) => Answer::done(),
            Ok(false) => refused(
                "No attempt could be allowed. Sending may no longer be held.",
                "Check the status and run the command again.",
            ),
            Err(refusal) => refusal,
        }
    })
}

impl<Signal: SignalService> DaemonHandler<Signal> {
    #[must_use]
    pub const fn new(
        queue: StateQueue<StateCommand>,
        signal: Arc<Signal>,
        stopping: watch::Receiver<bool>,
    ) -> Self {
        Self {
            queue,
            signal,
            stopping,
            hold: Mutex::new(None),
        }
    }

    fn hold(&self) -> MutexGuard<'_, Option<Hold>> {
        self.hold.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens what a held daemon had kept closed, once the state agrees.
    async fn enable_traffic(&self) -> Result<Answer, Answer> {
        if !ask_state(&self.queue, StateCommand::EnableTraffic).await? {
            return Ok(refused(
                "The upgrade has not allowed traffic yet. Nothing was changed.",
                "Run `sudo sig-comm upgrade --recover`.",
            ));
        }
        let mut hold = self.hold();
        let Some(Hold { layout, release }) = hold.take() else {
            return Ok(Answer::done());
        };
        match bind_served(&layout) {
            // Failing to hand them over means that the daemon is stopping.
            Ok(sockets) => {
                let _stopping = release.send(sockets);
                Ok(Answer::done())
            }
            Err(error) => {
                *hold = Some(Hold { layout, release });
                Ok(refused(&format!("{error}."), "Restart the service."))
            }
        }
    }

    fn trust(&self) -> TrustCommands<Signal> {
        TrustCommands {
            queue: self.queue.clone(),
            signal: Arc::clone(&self.signal),
            stopping: self.stopping.clone(),
        }
    }
}

/// Whether a command changes what a return to the old version would put back, or asks Signal.
const fn waits_for_an_upgrade(request: &Request) -> bool {
    match request {
        Request::Reload {}
        | Request::Link {}
        | Request::TrustContact { .. }
        | Request::Untrust { .. }
        | Request::Rename { .. }
        | Request::Verify { .. }
        | Request::TrustGroup { .. }
        | Request::ConfirmGroup { .. }
        // Changes nothing, but asks Signal, which a held daemon keeps away from.
        | Request::InspectPending { .. } => true,
        Request::Status {}
        | Request::Pending {}
        | Request::List {}
        | Request::Readiness {}
        | Request::EnableTraffic {} => false,
    }
}

impl<Signal: SignalService> ControlHandler for DaemonHandler<Signal> {
    async fn handle(&self, request: Request) -> Outcome {
        if waits_for_an_upgrade(&request) && self.hold().is_some() {
            return Outcome::Answer(refused(
                "An upgrade is in progress. Nothing was changed.",
                "Finish it with `sudo sig-comm upgrade --recover`.",
            ));
        }
        let answer = match request {
            Request::Status {} => ask_state(&self.queue, StateCommand::Status)
                .await
                .map(StatusReport::into_answer),
            Request::Reload {} => return reload(&self.queue).await,
            Request::Link {} => {
                let signal = Arc::clone(&self.signal);
                let queue = self.queue.clone();
                return Outcome::session(move |conversation| {
                    link_session::conduct(conversation, signal, queue)
                });
            }
            Request::TrustContact { account_id, alias } => {
                return self.trust().approve(&account_id, &alias).await;
            }
            Request::TrustGroup { group_id, alias } => {
                return self.trust().trust_group(&group_id, &alias).await;
            }
            Request::ConfirmGroup { alias } => return self.trust().confirm_group(&alias).await,
            Request::Untrust { alias } => return self.trust().untrust(&alias).await,
            Request::Rename { alias, new_alias } => {
                return self.trust().rename(&alias, &new_alias).await;
            }
            Request::Verify { alias } => return self.trust().verify(&alias).await,
            Request::Pending {} => return self.trust().pending().await,
            Request::InspectPending { account_id } => {
                return self.trust().inspect(&account_id).await;
            }
            Request::List {} => return self.trust().list().await,
            Request::Readiness {} => ask_state(&self.queue, StateCommand::Readiness)
                .await
                .map(ReadinessReport::into_answer),
            Request::EnableTraffic {} => self.enable_traffic().await,
        };
        Outcome::Answer(answer.unwrap_or_else(|refusal| refusal))
    }
}

/// Checks at start and then daily, off the threads that serve messages.
async fn check_disk_encryption(host: Arc<dyn HostSystem>, queue: WeakStateQueue<StateCommand>) {
    let mut interval = tokio::time::interval(DISK_ENCRYPTION_CHECK_INTERVAL);
    loop {
        interval.tick().await;
        let host = Arc::clone(&host);
        let queue = queue.clone();
        let started = thread::Builder::new().spawn(move || {
            let answer = host.disk_encryption();
            queue.submit_when_room(StateCommand::DiskEncryption(answer));
        });
        // Without a thread this check is skipped, and the next one is due tomorrow.
        let _skipped = started;
    }
}

/// Shows the watchdog that both threads move, those of an idle or offline daemon too.
async fn beat(queue: StateQueue<StateCommand>, mut stopped: watch::Receiver<bool>) {
    let mut interval = tokio::time::interval(PROGRESS_INTERVAL);
    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = stopped.wait_for(|is_stopping| *is_stopping) => return,
        }
        watchdog::main_moved();
        // A full queue is one the state thread is working through.
        let _busy = queue.submit(StateCommand::Heartbeat);
    }
}

/// Takes messages and serves apps and status callers, once nothing holds the daemon back.
async fn serve_traffic(
    open: Option<Sockets>,
    released: oneshot::Receiver<Sockets>,
    mut stopped: watch::Receiver<bool>,
    shared: Shared,
    connection: impl Future<Output = ()>,
) {
    let open = match open {
        Some(sockets) => Some(sockets),
        None => held_start::released(released, &mut stopped).await,
    };
    if let Some(Sockets { apps, status }) = open {
        tokio::join!(
            serve_apps(apps, shared.clone()),
            serve_status(status, shared),
            connection
        );
    }
}

/// What the daemon runs against: Signal, the computer and its clocks.
pub struct Surroundings<Signal> {
    pub signal: Signal,
    pub host: Arc<dyn HostSystem>,
    pub clock: Arc<dyn Clock>,
}

impl<Signal> fmt::Debug for Surroundings<Signal> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Surroundings")
            .finish_non_exhaustive()
    }
}

/// Serves until `stop` completes. `on_ready` runs once the sockets accept connections.
///
/// # Errors
/// Fails only when the daemon cannot own its folder or listen. Any other fault leaves it running
/// and blocked.
pub async fn serve<Signal: SignalService>(
    layout: Layout,
    surroundings: Surroundings<Signal>,
    warnings: Warnings,
    on_ready: impl FnOnce(),
    stop: impl Future<Output = ()>,
) -> Result<(), StartError> {
    let limits = AppLimits::default();
    serve_within(layout, surroundings, warnings, limits, on_ready, stop).await
}

/// [`serve`], with other limits on what apps and status callers may take.
///
/// # Errors
/// As [`serve`].
pub async fn serve_within<Signal: SignalService>(
    layout: Layout,
    surroundings: Surroundings<Signal>,
    warnings: Warnings,
    limits: AppLimits,
    on_ready: impl FnOnce(),
    stop: impl Future<Output = ()>,
) -> Result<(), StartError> {
    let owner = effective_user_id();
    prepare_private_folder(&layout.run_folder(), owner).map_err(|_cause| StartError::RunFolder)?;
    let _instance =
        InstanceLock::acquire(&layout.daemon_lock(), owner).map_err(|error| match error {
            LockError::Held => StartError::AlreadyRunning,
            LockError::Unusable => StartError::RunFolder,
        })?;
    // Listening starts before the data is opened, so that a fault in it can be asked about.
    let listener =
        bind_control_socket(&layout.control_socket()).map_err(|_cause| StartError::Socket)?;
    // A daemon an upgrade has asked to wait opens nothing else until it is allowed to.
    let is_held = held_start::is_marked(&layout.hold_marker());
    let open = if is_held {
        None
    } else {
        Some(bind_served(&layout)?)
    };
    let Surroundings {
        signal,
        host,
        clock,
    } = surroundings;
    let signal = Arc::new(signal);
    let state = DaemonState::start(
        layout.clone(),
        Arc::clone(&host),
        Arc::clone(&clock),
        warnings,
        signal.trust_roots(),
    );
    let link_changes = state.link_changes();
    let send_changes = state.send_changes();
    let group_changes = state.group_changes();
    let directory = state.directory();
    let deliveries = state.delivery_changes();
    let (queue, state_thread) = StateQueue::start(state).map_err(|_cause| StartError::Thread)?;
    let checks = tokio::spawn(check_disk_encryption(Arc::clone(&host), queue.downgrade()));
    let (stopping, stopped) = watch::channel(false);
    let connection = keep_connected(
        Surroundings {
            signal: Arc::clone(&signal),
            host: Arc::clone(&host),
            clock,
        },
        queue.clone(),
        link_changes,
        send_changes,
        group_changes,
        stopped.clone(),
    );
    let shared = Shared {
        deliveries,
        host: Arc::clone(&host),
        queue: queue.clone(),
        directory,
        limits,
        stopping: stopped.clone(),
        refusals: Refusals::default(),
    };
    let heartbeat = beat(queue.clone(), stopped.clone());
    let stopping_queue = queue.clone();
    let handler = DaemonHandler::new(queue, signal, stopped.clone());
    let (release, released) = oneshot::channel();
    if open.is_none() {
        *handler.hold() = Some(Hold {
            layout: layout.clone(),
            release,
        });
    }
    let traffic = serve_traffic(open, released, stopped.clone(), shared, connection);
    let server = serve_control(
        listener,
        host,
        Arc::new(handler),
        ControlLimits::default(),
        stopped,
    );

    record(LogEvent::Started);
    on_ready();
    let watch_for_stop = async {
        stop.await;
        record(LogEvent::Stopping);
        let _already_stopped = stopping.send(true);
    };
    tokio::join!(server, traffic, heartbeat, watch_for_stop);
    // Without this the next start cannot tell that this run ended as asked.
    let _unrecorded = ask_state(&stopping_queue, StateCommand::Stopping).await;
    // The state thread ends once nothing can ask it anything.
    drop(stopping_queue);

    checks.abort();
    // A socket left behind is replaced at the next start.
    for socket in [
        layout.control_socket(),
        layout.app_socket(),
        layout.status_socket(),
    ] {
        let _left_behind = fs::remove_file(socket);
    }
    // Accepted changes finish before the folder is released. The thread cannot have panicked,
    // because a panic ends the process.
    let _finished = state_thread.join();
    Ok(())
}
