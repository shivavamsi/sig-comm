//! The administrator's socket. Only root is heard, within limits on connections, size and time.

use std::fmt;
use std::fs::{self, Permissions};
use std::io::{self, ErrorKind, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use sig_comm_contract::control::{Answer, Confirmation, Details, Request, parse, to_line};
use sig_comm_contract::lines::{LineBuffer, LineTooLong};
use sig_comm_core::host::HostSystem;
use sig_comm_core::limits::{
    CONFIRMATION_TIME_LIMIT, CONTROL_CONNECTIONS, CONTROL_LINE_BYTES, CONTROL_REQUEST_TIME_LIMIT,
};
use sig_comm_platform::private_files::effective_user_id;
use sig_comm_platform::random::random_bytes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

const SOCKET_MODE: u32 = 0o600;
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

pub type Applied = Pin<Box<dyn Future<Output = Answer> + Send>>;

pub type Running = Pin<Box<dyn Future<Output = ()> + Send>>;

/// What a command leads to: an answer, a change that waits to be confirmed, or a conversation.
pub enum Outcome {
    Answer(Answer),
    /// `apply` must check that what `details` showed is still true.
    Confirm {
        details: Details,
        apply: Box<dyn FnOnce() -> Applied + Send>,
    },
    /// A command of several steps, which answers for itself.
    Session(Box<dyn FnOnce(Conversation) -> Running + Send>),
}

impl fmt::Debug for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answer(answer) => formatter.debug_tuple("Answer").field(answer).finish(),
            Self::Confirm { .. } => formatter.write_str("Confirm"),
            Self::Session(_) => formatter.write_str("Session"),
        }
    }
}

impl Outcome {
    #[must_use]
    pub fn confirm<Change, Completion>(details: Details, apply: Change) -> Self
    where
        Change: FnOnce() -> Completion + Send + 'static,
        Completion: Future<Output = Answer> + Send + 'static,
    {
        Self::Confirm {
            details,
            apply: Box::new(move || Box::pin(apply())),
        }
    }

    #[must_use]
    pub fn session<Steps, Completion>(steps: Steps) -> Self
    where
        Steps: FnOnce(Conversation) -> Completion + Send + 'static,
        Completion: Future<Output = ()> + Send + 'static,
    {
        Self::Session(Box::new(move |conversation| Box::pin(steps(conversation))))
    }
}

pub trait ControlHandler: Send + Sync + 'static {
    fn handle(&self, request: Request) -> impl Future<Output = Outcome> + Send;
}

#[derive(Debug, Clone, Copy)]
pub struct ControlLimits {
    pub connections: usize,
    pub request_time: Duration,
    pub confirmation_time: Duration,
}

impl Default for ControlLimits {
    fn default() -> Self {
        Self {
            connections: CONTROL_CONNECTIONS,
            request_time: CONTROL_REQUEST_TIME_LIMIT,
            confirmation_time: CONFIRMATION_TIME_LIMIT,
        }
    }
}

/// The control socket, which only its owner and root can connect to.
///
/// # Errors
/// Refuses to replace a link, another kind of file or another account's socket.
pub fn bind_control_socket(path: &Path) -> io::Result<UnixListener> {
    bind_socket(path, SOCKET_MODE)
}

/// Binds a socket, replacing only one that an earlier daemon of this account left behind. The
/// caller must own the folder's lock, so that no daemon is still listening on it.
///
/// # Errors
/// Refuses to replace a link, another kind of file or another account's socket.
pub(crate) fn bind_socket(path: &Path, mode: u32) -> io::Result<UnixListener> {
    match fs::symlink_metadata(path) {
        Ok(left) if left.file_type().is_socket() && left.uid() == effective_user_id() => {
            fs::remove_file(path)?;
        }
        Ok(_) => return Err(ErrorKind::AlreadyExists.into()),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let listener = UnixListener::bind(path)?;
    fs::set_permissions(path, Permissions::from_mode(mode))?;
    Ok(listener)
}

/// Serves until `stopping` turns true, then lets the connections already open finish.
pub async fn serve_control<Handler: ControlHandler>(
    listener: UnixListener,
    host: Arc<dyn HostSystem>,
    handler: Arc<Handler>,
    limits: ControlLimits,
    mut stopping: watch::Receiver<bool>,
) {
    let places = Arc::new(Semaphore::new(limits.connections));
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
        if !host.caller(stream.as_fd()).is_administrator() {
            continue;
        }
        while connections.try_join_next().is_some() {}
        match Arc::clone(&places).try_acquire_owned() {
            Ok(place) => {
                let connection = Connection::new(stream, limits, stopping.clone());
                connections.spawn(connection.converse(Arc::clone(&handler), place));
            }
            Err(_) => refuse_without_waiting(stream),
        }
    }
    while connections.join_next().await.is_some() {}
}

pub(crate) fn refused(reason: &str, next_step: &str) -> Answer {
    Answer::Refused {
        reason: reason.to_owned(),
        next_step: next_step.to_owned(),
    }
}

pub(crate) fn stopping_refusal() -> Answer {
    refused(
        "The daemon is stopping.",
        "Try again once it has started again.",
    )
}

fn not_understood() -> Answer {
    refused(
        "The request is not understood.",
        "Use the sig-comm program of the same version as the daemon.",
    )
}

/// The socket of a new connection has room for one short line, so this cannot stall the server.
fn refuse_without_waiting(stream: UnixStream) {
    let busy = refused(
        "The daemon is busy with other administrator commands.",
        "Try again in a moment.",
    );
    if let Ok(mut stream) = stream.into_std() {
        let _gone = stream.write_all(&to_line(&busy));
    }
}

/// The administrator's connection, held by a command that takes several steps.
pub struct Conversation(Connection);

impl fmt::Debug for Conversation {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Conversation")
            .finish_non_exhaustive()
    }
}

impl Conversation {
    pub async fn show(&mut self, details: Details) {
        self.0.send(&Answer::Show { details }).await;
    }

    /// Shows `details` and waits for this connection to accept exactly them. Nothing is returned
    /// when the caller is gone or too slow.
    pub async fn confirm(&mut self, details: Details) -> Option<Result<(), Answer>> {
        self.0.confirmation(details).await
    }

    /// Completes once the caller leaves or speaks out of turn, or the daemon stops. The answer is
    /// what there is to tell a caller who is still there.
    pub async fn interrupted(&mut self) -> Option<Answer> {
        let mut stopping = self.0.stopping.clone();
        tokio::select! {
            line = self.0.next_line() => line.map(|_line| not_understood()),
            _ = stopping.wait_for(|&is_stopping| is_stopping) => Some(stopping_refusal()),
        }
    }

    /// Completes once the daemon stops, whether or not the caller is still there.
    pub async fn stopping(&mut self) {
        let _stopping_or_gone = self.0.stopping.wait_for(|&is_stopping| is_stopping).await;
    }

    pub async fn finish(mut self, answer: Answer) {
        self.0.send(&answer).await;
    }
}

struct Connection {
    stream: UnixStream,
    received: LineBuffer,
    limits: ControlLimits,
    stopping: watch::Receiver<bool>,
}

impl Connection {
    const fn new(
        stream: UnixStream,
        limits: ControlLimits,
        stopping: watch::Receiver<bool>,
    ) -> Self {
        Self {
            stream,
            received: LineBuffer::with_limit(CONTROL_LINE_BYTES),
            limits,
            stopping,
        }
    }

    fn is_stopping(&self) -> bool {
        *self.stopping.borrow()
    }

    /// One command, and its confirmation if it asks for one. A caller that is too slow is dropped.
    async fn converse<Handler: ControlHandler>(
        mut self,
        handler: Arc<Handler>,
        _place: OwnedSemaphorePermit,
    ) {
        let Some(line) = self.line_within(self.limits.request_time).await else {
            return;
        };
        let answer = match line.map(|line| parse::<Request>(&line)) {
            Err(LineTooLong) => refused("The request is too large.", "Send a shorter request."),
            Ok(Err(_)) => not_understood(),
            Ok(Ok(_)) if self.is_stopping() => stopping_refusal(),
            Ok(Ok(request)) => match handler.handle(request).await {
                Outcome::Answer(answer) => answer,
                Outcome::Confirm { details, apply } => match self.confirmation(details).await {
                    Some(Ok(())) => apply().await,
                    Some(Err(refusal)) => refusal,
                    None => return,
                },
                Outcome::Session(steps) => return steps(Conversation(self)).await,
            },
        };
        self.send(&answer).await;
    }

    /// Shows `details` and waits for this connection to accept exactly them. A token is made for
    /// this connection alone and is read once.
    async fn confirmation(&mut self, details: Details) -> Option<Result<(), Answer>> {
        let Ok(random) = random_bytes::<{ size_of::<u128>() }>() else {
            return Some(Err(refused(
                "No confirmation can be asked for.",
                "Check the system, then try again.",
            )));
        };
        let token = format!("{:032x}", u128::from_be_bytes(random));
        let question = Answer::Confirm {
            token: token.clone(),
            details,
        };
        self.send(&question).await;

        let time_limit = self.limits.confirmation_time;
        let mut stopping = self.stopping.clone();
        let line = tokio::select! {
            line = self.line_within(time_limit) => line?,
            _ = stopping.wait_for(|&is_stopping| is_stopping) => {
                return Some(Err(stopping_refusal()));
            }
        };
        let Ok(Ok(confirmation)) = line.map(|line| parse::<Confirmation>(&line)) else {
            return Some(Err(not_understood()));
        };
        Some(self.judge(&confirmation, &token))
    }

    fn judge(&self, confirmation: &Confirmation, token: &str) -> Result<(), Answer> {
        if confirmation.token != token {
            Err(refused(
                "The confirmation does not match what was shown.",
                "Run the command again.",
            ))
        } else if !confirmation.accepted {
            Err(refused("The change was declined.", "Nothing was changed."))
        } else if self.is_stopping() {
            Err(stopping_refusal())
        } else {
            Ok(())
        }
    }

    async fn line_within(&mut self, time_limit: Duration) -> Option<Result<Vec<u8>, LineTooLong>> {
        timeout(time_limit, self.next_line()).await.ok()?
    }

    async fn next_line(&mut self) -> Option<Result<Vec<u8>, LineTooLong>> {
        let mut chunk = [0; 4_096];
        loop {
            match self.received.take_line() {
                Ok(Some(line)) => return Some(Ok(line)),
                Ok(None) => {}
                Err(too_long) => return Some(Err(too_long)),
            }
            match self.stream.read(&mut chunk).await {
                Ok(0) | Err(_) => return None,
                Ok(length) => self.received.push(&chunk[..length]),
            }
        }
    }

    /// A caller that stops reading is given no longer than one that stops writing.
    async fn send(&mut self, answer: &Answer) {
        let line = to_line(answer);
        let _gone = timeout(self.limits.request_time, self.stream.write_all(&line)).await;
    }
}
