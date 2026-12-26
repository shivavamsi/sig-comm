//! The administrator's side of a control connection. Nothing is sent before the other side has
//! proved to be the daemon's account.

use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use sig_comm_core::host::{Caller, HostSystem};
use sig_comm_core::limits::CONTROL_ANSWER_BYTES;

use crate::control::{Answer, Confirmation, Request, parse, to_line};
use crate::lines::LineBuffer;

/// Longer than any command takes, so a silent daemon does not hold the administrator forever.
const ANSWER_TIME_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientError {
    Unreachable,
    NotPermitted,
    NotTheDaemon,
    BadAnswer,
}

impl fmt::Display for ClientError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Unreachable => "the daemon is not running or cannot be reached",
            Self::NotPermitted => "this needs administrator rights; run it with sudo",
            Self::NotTheDaemon => {
                "the socket does not belong to the sig-comm account, so nothing was sent"
            }
            Self::BadAnswer => "the daemon gave no usable answer",
        })
    }
}

impl std::error::Error for ClientError {}

/// Connects to one of the daemon's sockets, and only if `service_user` owns it and is listening
/// on it. Nothing is sent.
///
/// # Errors
/// Fails when the daemon cannot be reached or verified.
pub fn connect_to_daemon(
    socket: &Path,
    service_user: u32,
    host: &impl HostSystem,
) -> Result<UnixStream, ClientError> {
    let metadata = fs::symlink_metadata(socket).map_err(|error| unreachable(&error))?;
    if !metadata.file_type().is_socket() || metadata.uid() != service_user {
        return Err(ClientError::NotTheDaemon);
    }
    let stream = UnixStream::connect(socket).map_err(|error| unreachable(&error))?;
    if host.caller(stream.as_fd()) != Caller::User(service_user) {
        return Err(ClientError::NotTheDaemon);
    }
    Ok(stream)
}

#[derive(Debug)]
pub struct ControlClient {
    stream: UnixStream,
    received: LineBuffer,
}

impl ControlClient {
    /// Connects only to a socket that `service_user` owns and is listening on.
    ///
    /// # Errors
    /// Fails without sending anything when the daemon cannot be reached or verified.
    pub fn connect(
        socket: &Path,
        service_user: u32,
        host: &impl HostSystem,
    ) -> Result<Self, ClientError> {
        let stream = connect_to_daemon(socket, service_user, host)?;
        // Fails once the daemon has hung up, which it does at once on a caller it refuses.
        stream
            .set_read_timeout(Some(ANSWER_TIME_LIMIT))
            .map_err(|_cause| ClientError::BadAnswer)?;
        Ok(Self {
            stream,
            received: LineBuffer::with_limit(CONTROL_ANSWER_BYTES),
        })
    }

    /// # Errors
    /// Fails when the daemon gives no usable answer.
    pub fn request(&mut self, request: &Request) -> Result<Answer, ClientError> {
        self.exchange(request)
    }

    /// Replaces the time each answer may take, for a command with longer steps.
    ///
    /// # Errors
    /// Fails when the connection is already gone.
    pub fn set_answer_time_limit(&mut self, limit: Duration) -> Result<(), ClientError> {
        self.stream
            .set_read_timeout(Some(limit))
            .map_err(|_cause| ClientError::BadAnswer)
    }

    /// Answers a request for confirmation on the same connection.
    ///
    /// # Errors
    /// Fails when the daemon gives no usable answer.
    pub fn confirm(&mut self, confirmation: &Confirmation) -> Result<Answer, ClientError> {
        self.exchange(confirmation)
    }

    /// The answer that follows the last one, for a command that sends several.
    ///
    /// # Errors
    /// Fails when the daemon gives no usable answer in time.
    pub fn next_answer(&mut self) -> Result<Answer, ClientError> {
        let mut chunk = [0; 4_096];
        loop {
            let line = self
                .received
                .take_line()
                .map_err(|_too_long| ClientError::BadAnswer)?;
            if let Some(line) = line {
                return parse(&line).map_err(|_malformed| ClientError::BadAnswer);
            }
            match self.stream.read(&mut chunk) {
                Ok(0) | Err(_) => return Err(ClientError::BadAnswer),
                Ok(length) => self.received.push(&chunk[..length]),
            }
        }
    }

    fn exchange(&mut self, message: &impl Serialize) -> Result<Answer, ClientError> {
        // The daemon may have answered and hung up while the administrator was still typing, so
        // what it said is read even when nothing more can be sent.
        let _sent_or_gone = self.stream.write_all(&to_line(message));
        self.next_answer()
    }
}

fn unreachable(error: &std::io::Error) -> ClientError {
    if error.kind() == ErrorKind::PermissionDenied {
        ClientError::NotPermitted
    } else {
        ClientError::Unreachable
    }
}
