//! The terminal's connection to the daemon, as the app named `terminal`. It is an app like any
//! other: it keeps nothing, and takes an event over only after it was shown.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread;

use sig_comm_contract::client::{ClientError, connect_to_daemon};
use sig_comm_contract::notification::Notification;
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::{
    AckRequest, HelloRequest, Incoming as Numbered, Request, RequestId, SendRequest, request_line,
};
use sig_comm_contract::response::{
    DeserializeOwned, Empty, HelloResult, ServerLine, read_result, read_server_line,
};
use sig_comm_contract::session::VERSION;
use sig_comm_core::client_request::{ClientId, ScopeId};
use sig_comm_core::host::HostSystem;
use sig_comm_core::limits::APP_LINE_BYTES;
use sig_comm_core::name::Name;
use sig_comm_platform::random::random_bytes;

use crate::display;

/// The name under which the settings assign chats to the terminal.
pub const APP_NAME: &str = "terminal";
/// What may wait between the two threads and the one that acts.
const WAITING_AHEAD: usize = 4;

/// Why a messaging command ended without doing what was asked.
#[derive(Debug)]
pub enum Failure {
    /// Nothing was asked: the daemon cannot be reached or verified.
    Unreachable(ClientError),
    Refused(Rejection),
    /// The daemon closed the connection, or said something that is no part of the protocol.
    Closed,
    /// What there was to show could not be written.
    Output,
    /// What was given cannot be sent.
    Input(&'static str),
    /// Whether the text was accepted cannot be known.
    Unknown,
    /// A chat ended after refusing something typed. Each refusal was said when it happened.
    NotAllSent,
}

/// What a person typed.
#[derive(Debug)]
pub enum Typed {
    Line(String),
    TooLong,
    NotText,
    End,
}

/// What the program waits for: the daemon's lines and, in a chat, the person's.
#[derive(Debug)]
pub enum Arrived {
    Server(ServerLine),
    Closed,
    Typed(Typed),
}

/// What became of the next thing that arrived.
#[derive(Debug)]
pub enum Next {
    Handled,
    ReplayEnd,
    Typed(Typed),
}

#[derive(Debug)]
pub struct Session {
    stream: UnixStream,
    arrivals: Receiver<Arrived>,
    sender: SyncSender<Arrived>,
    /// What arrived while an answer was awaited.
    kept: VecDeque<Arrived>,
    scope_id: String,
    requests: u64,
}

fn read_lines(stream: UnixStream, arrivals: &SyncSender<Arrived>) {
    let mut reader = BufReader::new(stream);
    let limit = u64::try_from(APP_LINE_BYTES).map_or(u64::MAX, |longest| longest + 1);
    loop {
        let mut line = Vec::new();
        let read = reader.by_ref().take(limit).read_until(b'\n', &mut line);
        let arrived = match (read, line.pop()) {
            (Ok(_), Some(b'\n')) => {
                read_server_line(&line).map_or(Arrived::Closed, Arrived::Server)
            }
            _ => Arrived::Closed,
        };
        let is_over = matches!(arrived, Arrived::Closed);
        if arrivals.send(arrived).is_err() || is_over {
            return;
        }
    }
}

impl Session {
    /// Introduces itself to a daemon that `service_user` is proved to run.
    ///
    /// # Errors
    /// Fails when the daemon cannot be reached or verified, or refuses the introduction.
    pub fn open(
        socket: &Path,
        service_user: u32,
        host: &impl HostSystem,
        chat: Option<&Name>,
    ) -> Result<Self, Failure> {
        let stream = connect_to_daemon(socket, service_user, host).map_err(Failure::Unreachable)?;
        let reading = stream.try_clone().map_err(|_cause| Failure::Closed)?;
        let (sender, arrivals) = sync_channel(WAITING_AHEAD);
        let lines = sender.clone();
        thread::spawn(move || read_lines(reading, &lines));
        let mut session = Self {
            stream,
            arrivals,
            sender,
            kept: VecDeque::new(),
            scope_id: String::new(),
            requests: 0,
        };
        let app = Name::parse(APP_NAME).ok_or(Failure::Closed)?;
        let hello = Request::Hello(HelloRequest {
            app,
            version: VERSION,
            chat: chat.cloned(),
        });
        session.scope_id = session.ask::<HelloResult>(hello)?.scope_id;
        Ok(session)
    }

    /// The scope the daemon told of, which every send repeats.
    #[must_use]
    pub fn scope_id(&self) -> &str {
        &self.scope_id
    }

    /// Where another thread puts what a person typed.
    #[must_use]
    pub fn typed_lines(&self) -> SyncSender<Arrived> {
        self.sender.clone()
    }

    /// One text for `chat`, under a client ID of its own.
    ///
    /// # Errors
    /// Fails when the system gives no random bytes, or the daemon's scope was not one.
    pub fn send_request(&self, chat: &Name, text: &str) -> Result<SendRequest, Failure> {
        let random: [u8; 16] =
            random_bytes().map_err(|_cause| Failure::Input("no client ID could be made"))?;
        let mark = format!("t-{:032x}", u128::from_be_bytes(random));
        Ok(SendRequest {
            scope_id: ScopeId::parse(&self.scope_id).ok_or(Failure::Closed)?,
            client_id: ClientId::parse(&mark).ok_or(Failure::Closed)?,
            chat: chat.clone(),
            text: text.to_owned(),
            format: None,
            quote_id: None,
            ttl_ms: None,
        })
    }

    /// Asks and waits for the answer. What else arrives meanwhile is kept for later.
    ///
    /// # Errors
    /// Fails when the daemon refuses, or the connection closes before it has answered.
    pub fn ask<Answer: DeserializeOwned>(&mut self, request: Request) -> Result<Answer, Failure> {
        self.requests += 1;
        let id = RequestId::Number(self.requests);
        let line = request_line(&Numbered {
            id: id.clone(),
            request,
        });
        self.stream
            .write_all(&line)
            .map_err(|_cause| Failure::Closed)?;
        loop {
            match self.arrivals.recv() {
                Ok(Arrived::Server(ServerLine::Result { id: of, result })) if of == id => {
                    return read_result(result).ok_or(Failure::Closed);
                }
                // An error without an ID is about a line that could not be read.
                Ok(Arrived::Server(ServerLine::Error { id: of, rejection }))
                    if of.as_ref().is_none_or(|of| *of == id) =>
                {
                    return Err(Failure::Refused(rejection));
                }
                Ok(Arrived::Closed) | Err(_) => return Err(Failure::Closed),
                Ok(other) => self.kept.push_back(other),
            }
        }
    }

    /// Acts on the next thing that arrived. An event is shown and then taken over.
    ///
    /// # Errors
    /// Fails when the connection closes or the event cannot be written.
    pub fn follow(&mut self, output: &mut dyn Write) -> Result<Next, Failure> {
        let arrived = self
            .kept
            .pop_front()
            .unwrap_or_else(|| self.arrivals.recv().unwrap_or(Arrived::Closed));
        match arrived {
            Arrived::Server(ServerLine::Notification(Notification::ReplayEnd {})) => {
                Ok(Next::ReplayEnd)
            }
            Arrived::Server(ServerLine::Notification(event)) => {
                self.show(&event, output)?;
                Ok(Next::Handled)
            }
            Arrived::Server(ServerLine::Result { .. }) => Ok(Next::Handled),
            Arrived::Server(ServerLine::Error { rejection, .. }) => {
                Err(Failure::Refused(rejection))
            }
            Arrived::Typed(typed) => Ok(Next::Typed(typed)),
            Arrived::Closed => Err(Failure::Closed),
        }
    }

    /// Shows what waited when the app introduced itself.
    ///
    /// # Errors
    /// As [`Session::follow`].
    pub fn replay(&mut self, output: &mut dyn Write) -> Result<(), Failure> {
        while !matches!(self.follow(output)?, Next::ReplayEnd) {}
        Ok(())
    }

    /// Shows one event and takes it over, in that order: what could not be written and flushed
    /// stays waiting.
    fn show(&mut self, event: &Notification, output: &mut dyn Write) -> Result<(), Failure> {
        let (event_id, text) = match event {
            Notification::Message(message) => {
                let when = message.sent_at_ms.map(display::local_time);
                let text = display::message(message, when.as_deref());
                (&message.event_id, text)
            }
            Notification::Delivery(delivery) => (&delivery.event_id, display::delivery(delivery)),
            Notification::Health { .. } | Notification::ReplayEnd {} => return Ok(()),
        };
        writeln!(output, "{text}")
            .and_then(|()| output.flush())
            .map_err(|_cause| Failure::Output)?;
        let event_id = event_id.clone();
        self.ask::<Empty>(Request::Ack(AckRequest { event_id }))?;
        Ok(())
    }
}

impl Drop for Session {
    /// Ends the reading thread, which would otherwise wait for the daemon.
    fn drop(&mut self) {
        let _closed_already = self.stream.shutdown(Shutdown::Both);
    }
}
