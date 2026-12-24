//! One status answer for each caller who may have it, then the connection closes. Nothing is read.

use std::os::fd::AsFd;
use std::sync::Arc;

use sig_comm_contract::control::to_line;
use sig_comm_core::host::{Account, Caller, HostSystem, ROOT_USER};
use sig_comm_platform::private_files::effective_user_id;
use tokio::io::AsyncWriteExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::task::{JoinSet, spawn_blocking};
use tokio::time::{sleep, timeout};

use crate::app_socket::Shared;
use crate::serve::ask_state;
use crate::state::{Directory, StateCommand};

const ACCEPT_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(100);

/// Whether the caller is the administrator, the service or a configured app. Without settings
/// only root can be told apart from anyone else.
fn is_known(user_id: u32, directory: &Directory) -> bool {
    user_id == ROOT_USER
        || (directory.has_settings
            && (user_id == effective_user_id() || directory.configured_users.contains(&user_id)))
}

/// Looking an account up can take a program of its own, so it runs beside the other work.
async fn is_administrator(host: Arc<dyn HostSystem>, user_id: u32) -> bool {
    let found = spawn_blocking(move || host.account(user_id)).await;
    matches!(found, Ok(Account::Administrator))
}

async fn answer(mut stream: UnixStream, user_id: u32, shared: Shared) {
    let is_allowed = {
        let directory = Arc::clone(&shared.directory.borrow());
        is_known(user_id, &directory)
            || (directory.has_settings && is_administrator(Arc::clone(&shared.host), user_id).await)
    };
    if !is_allowed {
        shared.refusals.count();
        return;
    }
    let asked = |reply| StateCommand::StatusFor(user_id, reply);
    if let Ok(report) = ask_state(&shared.queue, asked).await {
        let _gone = stream.write_all(&to_line(&report.into_answer())).await;
    }
}

/// Serves until `stopping` turns true. A caller beyond the number allowed is turned away at once.
pub(crate) async fn serve_status(listener: UnixListener, shared: Shared) {
    let mut stopping = shared.stopping.clone();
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
        let Caller::User(user_id) = shared.host.caller(stream.as_fd()) else {
            shared.refusals.count();
            continue;
        };
        while connections.try_join_next().is_some() {}
        // Read each time, so that a lower limit holds at once.
        let limit = shared.directory.borrow().status_connections.max(1);
        if connections.len() >= limit {
            continue;
        }
        let time_limit = shared.limits.status_time;
        let answered = answer(stream, user_id, shared.clone());
        connections.spawn(async move {
            let _too_slow = timeout(time_limit, answered).await;
        });
    }
    while connections.join_next().await.is_some() {}
}
