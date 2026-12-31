//! One app's connection: its introduction, then its requests and what is owed to it, until it
//! leaves, stalls or loses what it was admitted for.

use std::io::ErrorKind;
use std::sync::Arc;

use sig_comm_contract::lines::LineBuffer;
use sig_comm_contract::notification::{Notification, notification_line};
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::{HelloRequest, Request, RequestId, SendRequest};
use sig_comm_contract::response::{
    Accepted, Empty, HealthResult, HelloResult, error_line, result_line,
};
use sig_comm_contract::session::{Session, VERSION};
use sig_comm_core::assignment::AssignmentId;
use sig_comm_core::limits::APP_LINE_BYTES;
use sig_comm_core::replay::Replay;
use tokio::io::AsyncReadExt;
use tokio::net::UnixStream;
use tokio::sync::{OwnedSemaphorePermit, oneshot};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep_until, timeout};

use crate::app_socket::Shared;
use crate::connection_task::stop_requested;
use crate::state::{AppCommand, Condition, Directory, SessionKey, StateCommand};

const READ_AT_ONCE: usize = 16 * 1024;

/// What the connection does next.
enum Turn {
    Answer(Result<Vec<u8>, Rejection>),
    /// Write what is owed to the app.
    Deliver,
    /// Write the health, if it has changed.
    TellHealth,
    /// Close without a word.
    Close,
}

pub(crate) struct AppConnection {
    stream: UnixStream,
    user_id: u32,
    shared: Shared,
    received: LineBuffer,
    /// By when the line that has begun must have ended.
    line_due: Option<Instant>,
    session: Session,
    /// What the introduction opened, and the app's place among the connected.
    opened: Option<Arc<SessionKey>>,
    /// The chats this connection may be told about, as they were last looked at.
    assignments: Vec<AssignmentId>,
    replay: Replay,
    /// When the end of the replay stops waiting for what is held back.
    replay_due: Option<Instant>,
    /// Whether something may be owed that has not been written.
    is_owed: bool,
    /// What the app was last told of the service. Only the newest state is compared with it, so
    /// changes in between are never queued.
    told: Option<Condition>,
    /// When the health is looked at again.
    health_due: Instant,
    /// Requests and what is owed take turns, so that neither holds the other up for ever.
    has_just_answered: bool,
}

impl AppConnection {
    pub(crate) fn new(stream: UnixStream, user_id: u32, shared: Shared) -> Self {
        Self {
            stream,
            user_id,
            shared,
            received: LineBuffer::with_limit(APP_LINE_BYTES),
            line_due: None,
            session: Session::default(),
            opened: None,
            assignments: Vec::new(),
            replay: Replay::default(),
            replay_due: None,
            is_owed: false,
            told: None,
            health_due: Instant::now(),
            has_just_answered: false,
        }
    }

    pub(crate) async fn converse(mut self, pending: OwnedSemaphorePermit) {
        let mut pending = Some(pending);
        let introduction_due = Instant::now() + self.shared.limits.hello_time;
        loop {
            match self.next_turn(introduction_due).await {
                Turn::Close => break,
                Turn::Deliver => {
                    if !self.deliver().await {
                        break;
                    }
                }
                Turn::TellHealth => {
                    if !self.tell_health().await {
                        break;
                    }
                }
                Turn::Answer(line) => {
                    let (answer, must_close) = match line {
                        Ok(line) => match self.answer(&line).await {
                            Some(answer) => answer,
                            None => break,
                        },
                        Err(rejection) => (error_line(None, rejection), true),
                    };
                    if self.session.is_open() {
                        pending = None;
                    }
                    if !self.write(&answer, None).await || must_close {
                        break;
                    }
                }
            }
        }
        drop(pending);
    }

    /// Whether what the app was admitted for is still there, and its account with it. A chat
    /// taken from it ends the connection, so that a line of that chat is not finished.
    fn still_serves(&mut self) -> bool {
        let directory = self.shared.directory.borrow();
        let app = match &self.opened {
            Some(session) => directory.app_of(self.user_id, &session.app),
            // It has not said which app it is, so any of its account's will do.
            None => directory.apps_of(self.user_id).next(),
        };
        let Some(app) = app else {
            return false;
        };
        if let Some(session) = &self.opened {
            if !session.is_in(&directory) {
                return false;
            }
            let held: Vec<AssignmentId> = app
                .chats
                .iter()
                .filter(|&&(chat, _)| session.chat.is_none_or(|(only, _)| only == chat))
                .map(|&(_, assignment)| assignment)
                .collect();
            if self.assignments.iter().any(|known| !held.contains(known)) {
                return false;
            }
            self.assignments = held;
        }
        self.shared.host.account_name(self.user_id).as_ref() == Some(&app.account_name)
    }

    /// Whether the account of an open connection is still the one that was admitted. Only the
    /// identity shows an account made anew, and telling it takes a program of its own, so it is
    /// asked beside the other work, before anything is taken from the app or given to it.
    async fn has_same_account(&self) -> bool {
        let Some(session) = &self.opened else {
            // `hello` checks it itself, and says why it refuses.
            return true;
        };
        let user_id = self.user_id;
        let admitted = self
            .shared
            .directory
            .borrow()
            .app_of(user_id, &session.app)
            .map(|app| app.identity);
        let Some(admitted) = admitted else {
            return false;
        };
        let host = Arc::clone(&self.shared.host);
        let found = spawn_blocking(move || host.account_identity(user_id)).await;
        matches!(found, Ok(Some(identity)) if identity == admitted)
    }

    /// Takes what the app has sent, without waiting for more.
    fn read_arrived(&mut self, chunk: &mut [u8]) -> bool {
        match self.stream.try_read(chunk) {
            Ok(0) => false,
            Ok(length) => {
                self.received.push(&chunk[..length]);
                true
            }
            Err(error) => error.kind() == ErrorKind::WouldBlock,
        }
    }

    async fn next_turn(&mut self, introduction_due: Instant) -> Turn {
        let mut chunk = vec![0; READ_AT_ONCE];
        loop {
            // Looked at here too, so that requests cannot put it off.
            if self.opened.is_some() && Instant::now() >= self.health_due {
                return Turn::TellHealth;
            }
            if self.is_owed && self.has_just_answered {
                self.has_just_answered = false;
                return Turn::Deliver;
            }
            let mut line = self.received.take_line();
            if matches!(line, Ok(None)) {
                if !self.read_arrived(&mut chunk) {
                    return Turn::Close;
                }
                line = self.received.take_line();
            }
            match line {
                Ok(Some(line)) => {
                    self.line_due = None;
                    self.has_just_answered = true;
                    return Turn::Answer(Ok(line));
                }
                Ok(None) => {}
                Err(_too_long) => return Turn::Answer(Err(Rejection::LineTooLong)),
            }
            if self.received.holds_part() {
                let limit = self.shared.limits.stall_time;
                self.line_due.get_or_insert_with(|| Instant::now() + limit);
            }
            if self.is_owed {
                return Turn::Deliver;
            }
            let is_waited_for = (!self.session.is_open()).then_some(introduction_due);
            let due = is_waited_for.into_iter().chain(self.line_due).min();
            tokio::select! {
                read = self.stream.read(&mut chunk) => match read {
                    Ok(0) | Err(_) => return Turn::Close,
                    Ok(length) => self.received.push(&chunk[..length]),
                },
                () = sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    return Turn::Close;
                }
                () = sleep_until(self.health_due), if self.opened.is_some() => {
                    return Turn::TellHealth;
                }
                () = sleep_until(self.replay_due.unwrap_or_else(Instant::now)),
                    if self.replay_due.is_some() =>
                {
                    self.replay_due = None;
                    self.replay.stop_waiting();
                    self.is_owed = true;
                }
                changed = self.shared.deliveries.changed(), if self.opened.is_some() => {
                    if changed.is_err() {
                        return Turn::Close;
                    }
                    self.is_owed = true;
                }
                changed = self.shared.directory.changed() => {
                    if changed.is_err() || !self.still_serves() {
                        return Turn::Close;
                    }
                    self.is_owed = self.opened.is_some();
                }
                () = stop_requested(&mut self.shared.stopping) => return Turn::Close,
            }
        }
    }

    /// Writes one line of what is owed, if there is one. False once the connection is to close.
    async fn deliver(&mut self) -> bool {
        let Some(session) = &self.opened else {
            return false;
        };
        let session = SessionKey::clone(session);
        if !self.still_serves() || !self.has_same_account().await {
            return false;
        }
        // What is saved after this shows as a change.
        self.shared.deliveries.borrow_and_update();
        let replay = std::mem::take(&mut self.replay);
        let asked = self.ask(|reply| AppCommand::Next {
            session,
            replay,
            reply,
        });
        let Ok(Ok((replay, line))) = asked.await else {
            return false;
        };
        self.replay = replay;
        if let Some(line) = line {
            return self.write(&line.bytes, line.own_generation).await;
        }
        self.is_owed = false;
        true
    }

    /// Writes the health if it differs from what the app knows. False once the connection is to
    /// close. It is asked no more often than the app may be told.
    async fn tell_health(&mut self) -> bool {
        self.health_due = Instant::now() + self.shared.limits.health_interval;
        let Some(session) = &self.opened else {
            return false;
        };
        let session = SessionKey::clone(session);
        if !self.still_serves() || !self.has_same_account().await {
            return false;
        }
        let looked = self.ask(|reply| AppCommand::Condition(session.clone(), reply));
        let Ok(now) = looked.await else {
            return false;
        };
        if self.told.as_ref() == Some(&now) {
            return true;
        }
        let asked = self.ask(|reply| AppCommand::Health(session, reply));
        let Ok(Ok(health)) = asked.await else {
            return false;
        };
        self.told = Some(Condition::of(&health));
        let notice = Notification::Health { health };
        self.write(&notification_line(&notice), None).await
    }

    /// The line to write back and whether to close after it. None closes at once.
    async fn answer(&mut self, line: &[u8]) -> Option<(Vec<u8>, bool)> {
        let incoming = match self.session.accept(line) {
            Ok(incoming) => incoming,
            Err(refusal) => {
                let line = error_line(refusal.id.as_ref(), refusal.rejection);
                return Some((line, self.session.is_closed()));
            }
        };
        let id = incoming.id;
        if !self.still_serves() || !self.has_same_account().await {
            return None;
        }
        let outcome = match incoming.request {
            Request::Hello(hello) => self.introduce(&id, hello).await,
            Request::Health => self.health(&id).await,
            Request::Ack(ack) => self.acknowledge(&id, ack.event_id).await,
            Request::Send(send) => self.send(&id, send).await,
        };
        Some(match outcome {
            Ok(line) => (line, false),
            Err(rejection) => {
                let is_about_access = matches!(
                    rejection,
                    Rejection::WrongApp | Rejection::DeniedChat | Rejection::AlreadyConnected
                );
                if is_about_access {
                    self.shared.refusals.count();
                }
                let must_close = self.session.refused(rejection);
                (error_line(Some(&id), rejection), must_close)
            }
        })
    }

    /// Puts a question to the state, waiting for room in its queue, which pauses reading.
    async fn ask<Reply: Send>(
        &self,
        command: impl FnOnce(oneshot::Sender<Reply>) -> AppCommand + Send,
    ) -> Result<Reply, Rejection> {
        let (reply, answer) = oneshot::channel();
        let command = StateCommand::App(command(reply));
        self.shared.queue.submit_waiting(command).await;
        answer.await.map_err(|_dropped| Rejection::Unavailable)
    }

    async fn introduce(
        &mut self,
        id: &RequestId,
        hello: HelloRequest,
    ) -> Result<Vec<u8>, Rejection> {
        let user_id = self.user_id;
        let welcome = self
            .ask(|reply| AppCommand::Hello {
                user_id,
                app: hello.app,
                chat: hello.chat,
                reply,
            })
            .await??;
        self.session
            .opened(welcome.session.chat.map(|(chat, _)| chat));
        // The answer to `hello` carries the health.
        let known = Condition::of(&welcome.health);
        let result = HelloResult {
            version: VERSION,
            health: welcome.health,
            scope_id: welcome.session.scope.as_str().to_owned(),
        };
        self.opened = Some(welcome.session);

        // Taken now, so that any chat lost from here on is noticed.
        let _serves = self.still_serves();
        self.replay = welcome.replay;
        self.replay_due = Some(Instant::now() + self.shared.limits.replay_wait);
        self.told = Some(known);
        self.health_due = Instant::now() + self.shared.limits.health_interval;
        self.is_owed = true;
        // The welcome is written before anything that is owed.
        self.has_just_answered = false;
        Ok(result_line(id, &result))
    }

    async fn send(&self, id: &RequestId, request: SendRequest) -> Result<Vec<u8>, Rejection> {
        let Some(session) = &self.opened else {
            return Err(Rejection::InvalidRequest);
        };
        let session = SessionKey::clone(session);
        let send = self
            .ask(|reply| AppCommand::Send {
                session,
                request,
                reply,
            })
            .await??;
        let send_id = send.to_string();
        Ok(result_line(id, &Accepted { send_id }))
    }

    async fn acknowledge(&self, id: &RequestId, event: String) -> Result<Vec<u8>, Rejection> {
        let Some(session) = &self.opened else {
            return Err(Rejection::InvalidRequest);
        };
        let session = SessionKey::clone(session);
        self.ask(|reply| AppCommand::Acknowledge {
            session,
            event,
            reply,
        })
        .await??;
        Ok(result_line(id, &Empty {}))
    }

    async fn health(&self, id: &RequestId) -> Result<Vec<u8>, Rejection> {
        let Some(session) = &self.opened else {
            return Err(Rejection::InvalidRequest);
        };
        let session = SessionKey::clone(session);
        let health = self
            .ask(|reply| AppCommand::Health(session, reply))
            .await??;
        Ok(result_line(id, &HealthResult { health }))
    }

    /// Whether the app is still to be given a text of its owner's that was chosen when it had
    /// been told `generation` times to take none.
    fn takes_own(&self, directory: &Directory, generation: u64) -> bool {
        self.opened
            .as_ref()
            .and_then(|session| directory.app_of(self.user_id, &session.app))
            .is_some_and(|app| app.own_messages == Some(generation))
    }

    /// Whether the connection is to stay. All of `bytes` is taken by then, unless it is a text of
    /// the owner's that the app is no longer given and none of it was. An app that takes nothing
    /// for too long is given up, as is one whose admission ends meanwhile.
    async fn write(&mut self, bytes: &[u8], own_generation: Option<u64>) -> bool {
        let mut written = 0;
        while written < bytes.len() {
            let limit = self.shared.limits.stall_time;
            tokio::select! {
                // A change is seen before anything more is written under it.
                biased;
                changed = self.shared.directory.changed() => {
                    if changed.is_err() || !self.still_serves() {
                        return false;
                    }
                }
                () = stop_requested(&mut self.shared.stopping) => return false,
                ready = timeout(limit, self.stream.writable()) => {
                    if !matches!(ready, Ok(Ok(()))) {
                        return false;
                    }
                }
            }
            // Held while writing, so that a reload that ends such a line ends after this write.
            let directory = self.shared.directory.borrow();
            if own_generation.is_some_and(|generation| !self.takes_own(&directory, generation)) {
                // A line that has begun cannot be taken back, only cut off.
                return written == 0;
            }
            match self.stream.try_write(&bytes[written..]) {
                Ok(length) if length > 0 => written += length,
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Ok(_) | Err(_) => return false,
            }
        }
        true
    }
}
