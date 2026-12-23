//! The running daemon: it owns its folder, answers the administrator and keeps watch.

use std::fmt;
use std::fs;
use std::sync::Arc;
use std::thread;

use sig_comm_contract::control::{Answer, Request};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::clock::Clock;
use sig_comm_core::health::{DISK_ENCRYPTION_CHECK_INTERVAL, Warnings};
use sig_comm_core::host::HostSystem;
use sig_comm_core::layout::Layout;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::readiness::BlockReason;
use sig_comm_core::signal_service::SignalService;
use sig_comm_platform::private_files::{effective_user_id, prepare_private_folder};
use tokio::sync::{oneshot, watch};

use crate::connection_task::keep_connected;
use crate::control_socket::{
    ControlHandler, ControlLimits, Outcome, bind_control_socket, refused, serve_control,
};
use crate::instance_lock::{InstanceLock, LockError};
use crate::link_session;
use crate::log_files::record;
use crate::state::DaemonState;
pub use crate::state::StateCommand;
use crate::state_thread::{StateQueue, WeakStateQueue};
use crate::trust_commands::TrustCommands;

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
            Self::Socket => "the control socket cannot be created",
            Self::Thread => "the state thread cannot be started",
        })
    }
}

impl std::error::Error for StartError {}

/// Answers the administrator's commands from the state thread.
pub struct DaemonHandler<Signal> {
    queue: StateQueue<StateCommand>,
    signal: Arc<Signal>,
    stopping: watch::Receiver<bool>,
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

fn reload_answer(outcome: Result<(), BlockReason>) -> Answer {
    match outcome {
        Ok(()) => Answer::done(),
        Err(reason) => refused(&reason.description(), reason.next_step()),
    }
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

impl<Signal: SignalService> ControlHandler for DaemonHandler<Signal> {
    async fn handle(&self, request: Request) -> Outcome {
        let answer = match request {
            Request::Status {} => ask_state(&self.queue, StateCommand::Status)
                .await
                .map(StatusReport::into_answer),
            Request::Reload {} => ask_state(&self.queue, StateCommand::Reload)
                .await
                .map(reload_answer),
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
            Request::Untrust { alias } => return self.trust().untrust(&alias).await,
            Request::Verify { alias } => return self.trust().verify(&alias).await,
            Request::Pending {} => return self.trust().pending().await,
            Request::List {} => return self.trust().list().await,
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

/// Serves until `stop` completes. `on_ready` runs once the control socket accepts connections.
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
        stopped.clone(),
    );
    let handler = Arc::new(DaemonHandler::new(queue, signal, stopped.clone()));
    let server = serve_control(listener, host, handler, ControlLimits::default(), stopped);

    record(LogEvent::Started);
    on_ready();
    let watch_for_stop = async {
        stop.await;
        record(LogEvent::Stopping);
        let _already_stopped = stopping.send(true);
    };
    tokio::join!(server, connection, watch_for_stop);

    checks.abort();
    // A socket left behind is replaced at the next start.
    let _left_behind = fs::remove_file(layout.control_socket());
    // Accepted changes finish before the folder is released. The thread cannot have panicked,
    // because a panic ends the process.
    let _finished = state_thread.join();
    Ok(())
}
