//! A stand-in for the daemon on the app socket. It speaks the protocol with the contract's own
//! types, keeps what waits until it is acknowledged and records what the terminal asked.

#![allow(dead_code, reason = "each test file uses a part of it")]

pub mod admin;

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use sig_comm_contract::notification::{
    ChatKind, Connection, DeliveryNotice, Health, MessageNotice, Notification, Outcome,
    notification_line,
};
use sig_comm_contract::rejection::Rejection;
use sig_comm_contract::request::{Request, SendRequest, read_request};
use sig_comm_contract::response::{Accepted, Empty, HelloResult, error_line, result_line};

/// 2026-12-21 09:14:02 UTC.
pub const SENT_AT_MS: u64 = 1_797_844_442_000;

pub fn message(event: &str, chat: &str, text: &str) -> Notification {
    Notification::Message(MessageNotice {
        event_id: event.to_owned(),
        chat_kind: ChatKind::Direct,
        chat_id: "5b0c9a52-0000-4000-8000-000000000001".to_owned(),
        chat: chat.to_owned(),
        sender_id: "5b0c9a52-0000-4000-8000-000000000001".to_owned(),
        sender_alias: Some(chat.to_owned()),
        text: text.to_owned(),
        sent_at_ms: Some(SENT_AT_MS),
        received_at_ms: SENT_AT_MS,
        delayed: false,
        is_own: false,
    })
}

pub fn delivery(event: &str, send: &str, outcome: Outcome, reason: Option<&str>) -> Notification {
    Notification::Delivery(DeliveryNotice {
        event_id: event.to_owned(),
        send_id: send.to_owned(),
        client_id: "c-1".to_owned(),
        outcome,
        reason: reason.map(str::to_owned),
        confirmed_parts: u16::from(outcome == Outcome::Sent),
        total_parts: 1,
        accepted_members: None,
        total_members: None,
    })
}

fn health() -> Health {
    Health {
        ready: true,
        connection: Connection::Connected,
        daemon_version: "0.1.0".to_owned(),
        libsignal_version: "0.0.0".to_owned(),
        waiting_events: 0,
        waiting_bytes: 0,
        unfinished_parts: 0,
        oldest_age_ms: None,
        blocked_chats: BTreeMap::new(),
        discarded: BTreeMap::new(),
        recovery_failures: 0,
        warnings: Vec::new(),
    }
}

/// What the stand-in does beside answering.
#[derive(Debug, Default)]
pub struct Behaviour {
    /// Events that wait, oldest first, until acknowledged.
    pub waiting: Vec<Notification>,
    /// Written once after the replay, as what arrives later.
    pub later: Vec<Notification>,
    /// The connection is closed after the replay, as when the app loses a chat.
    pub closes_after_replay: bool,
    pub refuses_hello: Option<Rejection>,
    pub refuses_send: Option<Rejection>,
    /// How many sends get no answer: the connection is closed instead.
    pub lost_send_answers: u32,
    /// The connection is closed in place of this many acknowledgements, which are not noted.
    pub lost_ack_answers: u32,
    /// Each connection after the first is told of another scope.
    pub changes_scope: bool,
    pub connections: u32,
    pub hello_apps: Vec<String>,
    pub hello_chats: Vec<Option<String>>,
    pub sends: Vec<SendRequest>,
    pub acknowledged: Vec<String>,
}

pub struct Daemon {
    pub base: PathBuf,
    pub behaviour: Arc<Mutex<Behaviour>>,
}

fn event_of(notification: &Notification) -> Option<&str> {
    match notification {
        Notification::Message(message) => Some(&message.event_id),
        Notification::Delivery(delivery) => Some(&delivery.event_id),
        Notification::Health { .. } | Notification::ReplayEnd {} => None,
    }
}

impl Daemon {
    pub fn start(behaviour: Behaviour) -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("sc-t{}-{number}", std::process::id()));
        fs::create_dir_all(base.join("run")).expect("folders");
        let listener = UnixListener::bind(base.join("run/sig-comm.sock")).expect("bound");
        let behaviour = Arc::new(Mutex::new(behaviour));
        let shared = Arc::clone(&behaviour);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let shared = Arc::clone(&shared);
                thread::spawn(move || serve(stream, &shared));
            }
        });
        Self { base, behaviour }
    }

    pub fn with_waiting(waiting: Vec<Notification>) -> Self {
        Self::start(Behaviour {
            waiting,
            ..Behaviour::default()
        })
    }

    pub fn socket(&self) -> PathBuf {
        self.base.join("run/sig-comm.sock")
    }

    pub fn path(&self) -> &Path {
        &self.base
    }

    pub fn behaviour(&self) -> std::sync::MutexGuard<'_, Behaviour> {
        self.behaviour.lock().expect("unpoisoned")
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.base);
    }
}

/// Answers one connection until it closes, or until it is told to close it.
fn serve(mut stream: UnixStream, shared: &Arc<Mutex<Behaviour>>) {
    let mut lines = BufReader::new(stream.try_clone().expect("cloned"));
    loop {
        let mut line = Vec::new();
        if lines.read_until(b'\n', &mut line).unwrap_or(0) == 0 {
            return;
        }
        line.pop();
        let incoming = read_request(&line).expect("the terminal writes good requests");
        let id = incoming.id;
        let mut behaviour = shared.lock().expect("unpoisoned");
        let mut answer = Vec::new();
        let mut closes = false;
        match incoming.request {
            Request::Hello(hello) => {
                behaviour.connections += 1;
                behaviour.hello_apps.push(hello.app.to_string());
                behaviour
                    .hello_chats
                    .push(hello.chat.as_ref().map(ToString::to_string));
                if let Some(refusal) = behaviour.refuses_hello {
                    answer = error_line(Some(&id), refusal);
                    closes = true;
                } else {
                    let changed = behaviour.changes_scope && behaviour.connections > 1;
                    let welcome = HelloResult {
                        version: 1,
                        health: health(),
                        scope_id: if changed { "scope-2" } else { "scope-1" }.to_owned(),
                    };
                    answer = result_line(&id, &welcome);
                    for event in &behaviour.waiting {
                        answer.extend(notification_line(event));
                    }
                    answer.extend(notification_line(&Notification::ReplayEnd {}));
                    for event in std::mem::take(&mut behaviour.later) {
                        answer.extend(notification_line(&event));
                        behaviour.waiting.push(event);
                    }
                    closes = behaviour.closes_after_replay;
                }
            }
            Request::Send(send) => {
                behaviour.sends.push(send);
                if behaviour.lost_send_answers > 0 {
                    behaviour.lost_send_answers -= 1;
                    closes = true;
                } else if let Some(refusal) = behaviour.refuses_send {
                    answer = error_line(Some(&id), refusal);
                } else {
                    let send_id = format!("s-{}", behaviour.sends.len());
                    answer = result_line(&id, &Accepted { send_id });
                }
            }
            Request::Ack(ack) => {
                if behaviour.lost_ack_answers > 0 {
                    behaviour.lost_ack_answers -= 1;
                    closes = true;
                } else {
                    behaviour
                        .waiting
                        .retain(|event| event_of(event) != Some(&ack.event_id));
                    behaviour.acknowledged.push(ack.event_id);
                    answer = result_line(&id, &Empty {});
                }
            }
            Request::Health => closes = true,
        }
        drop(behaviour);
        if stream.write_all(&answer).is_err() || closes {
            let _gone = stream.shutdown(std::net::Shutdown::Both);
            return;
        }
    }
}
