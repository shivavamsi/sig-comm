//! The socket apps connect to. Only the account of a configured app is heard, one connection for
//! each app, and few before they have introduced themselves.

use std::collections::HashSet;
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sig_comm_core::host::{Caller, HostSystem};
use sig_comm_core::limits::{
    APP_HEALTH_INTERVAL, APP_HELLO_TIME_LIMIT, APP_STALL_TIME_LIMIT, PENDING_APP_CONNECTIONS,
    STATUS_ANSWER_TIME_LIMIT,
};
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::name::Name;
use tokio::net::UnixListener;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::sleep;

use crate::app_connection::AppConnection;
use crate::log_files::record;
use crate::state::{Directory, StateCommand};
use crate::state_thread::StateQueue;

/// Anyone who can reach the folder may connect. The folder's access list decides who that is, and
/// every caller is checked besides.
pub const APP_SOCKET_MODE: u32 = 0o666;
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
pub struct AppLimits {
    /// Connections that have not yet introduced themselves.
    pub pending: usize,
    pub hello_time: Duration,
    /// For a line that was started, and for reading what waits.
    pub stall_time: Duration,
    pub status_time: Duration,
    /// The shortest time between two health notifications to one app.
    pub health_interval: Duration,
}

impl Default for AppLimits {
    fn default() -> Self {
        Self {
            pending: PENDING_APP_CONNECTIONS,
            hello_time: APP_HELLO_TIME_LIMIT,
            stall_time: APP_STALL_TIME_LIMIT,
            status_time: STATUS_ANSWER_TIME_LIMIT,
            health_interval: APP_HEALTH_INTERVAL,
        }
    }
}

/// The apps that are connected, so that a second connection does not displace the first.
#[derive(Debug, Clone, Default)]
pub(crate) struct Connected(Arc<Mutex<HashSet<Name>>>);

/// An app's place among the connected, given up when it is dropped.
#[derive(Debug)]
pub(crate) struct Claim {
    connected: Connected,
    app: Name,
}

impl Connected {
    /// The app's place, unless it is taken.
    pub(crate) fn claim(&self, app: Name) -> Option<Claim> {
        let mut apps = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        apps.insert(app.clone()).then(|| Claim {
            connected: self.clone(),
            app,
        })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut apps = self
            .connected
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        apps.remove(&self.app);
    }
}

/// How often callers have been turned away. Nothing about them is kept.
#[derive(Debug, Clone, Default)]
pub(crate) struct Refusals(Arc<AtomicU64>);

impl Refusals {
    /// Logged at 1, 2, 4 and so on, so that whoever keeps trying cannot fill the log.
    pub(crate) fn count(&self) {
        let total = self.0.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        if total.is_power_of_two() {
            record(LogEvent::ConnectionRefused(total));
        }
    }
}

/// What every connection shares.
#[derive(Clone)]
pub(crate) struct Shared {
    pub host: Arc<dyn HostSystem>,
    pub queue: StateQueue<StateCommand>,
    pub directory: watch::Receiver<Arc<Directory>>,
    /// Changes whenever something new may be owed to an app.
    pub deliveries: watch::Receiver<()>,
    pub limits: AppLimits,
    pub stopping: watch::Receiver<bool>,
    pub refusals: Refusals,
}

/// Serves apps until `stopping` turns true, then waits for their connections to end.
pub(crate) async fn serve_apps(listener: UnixListener, shared: Shared) {
    let mut stopping = shared.stopping.clone();
    let pending = Arc::new(Semaphore::new(shared.limits.pending));
    let connected = Connected::default();
    let mut connections = JoinSet::new();
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            _ = stopping.wait_for(|&is_stopping| is_stopping) => break,
        };
        let Ok((stream, _)) = accepted else {
            sleep(ACCEPT_RETRY_DELAY).await;
            continue;
        };
        // Nothing is read from anyone else, and nothing is said to them.
        let user_id = match shared.host.caller(stream.as_fd()) {
            Caller::User(user_id)
                if shared.directory.borrow().apps_of(user_id).next().is_some() =>
            {
                user_id
            }
            _ => {
                shared.refusals.count();
                continue;
            }
        };
        while connections.try_join_next().is_some() {}
        let Ok(place) = Arc::clone(&pending).try_acquire_owned() else {
            shared.refusals.count();
            continue;
        };
        let connection = AppConnection::new(stream, user_id, shared.clone(), connected.clone());
        connections.spawn(connection.converse(place));
    }
    while connections.join_next().await.is_some() {}
}
