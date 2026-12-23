//! What has arrived and not been dealt with, within fixed limits. While it is full, nothing more
//! is taken in. The limits are shared by all connections of one service, so what is still held
//! from an earlier connection counts against the next.

use std::sync::Arc;
use std::time::SystemTime;

use sig_comm_core::limits::{
    MAXIMUM_ENVELOPE_BYTES, MAXIMUM_PENDING_ENVELOPES, MAXIMUM_QUEUED_ENVELOPE_BYTES,
};
use sig_comm_core::signal_service::{ConnectionEvent, ConnectionLost, Envelope};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};

/// The message that is waiting for room counts towards the limit too.
const QUEUED_ENVELOPES: usize = MAXIMUM_PENDING_ENVELOPES - 1;

/// The room one message takes until it is dropped.
struct Room {
    _message: OwnedSemaphorePermit,
    _bytes: OwnedSemaphorePermit,
}

#[derive(Debug, Clone)]
pub(crate) struct Limits {
    messages: Arc<Semaphore>,
    bytes: Arc<Semaphore>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            messages: Arc::new(Semaphore::new(QUEUED_ENVELOPES)),
            bytes: Arc::new(Semaphore::new(MAXIMUM_QUEUED_ENVELOPE_BYTES)),
        }
    }
}

impl Limits {
    async fn make_room(&self, length: u32) -> Option<Room> {
        let message = Arc::clone(&self.messages).acquire_owned().await.ok()?;
        let bytes = Arc::clone(&self.bytes)
            .acquire_many_owned(length)
            .await
            .ok()?;
        Some(Room {
            _message: message,
            _bytes: bytes,
        })
    }
}

/// The receiving end of the connection.
#[derive(Debug)]
pub(crate) struct Intake {
    events: mpsc::Sender<ConnectionEvent>,
    limits: Limits,
}

/// The daemon's end.
#[derive(Debug)]
pub(crate) struct Events {
    events: mpsc::Receiver<ConnectionEvent>,
}

pub(crate) fn open(limits: &Limits) -> (Intake, Events) {
    let (sender, receiver) = mpsc::channel(MAXIMUM_PENDING_ENVELOPES);
    let intake = Intake {
        events: sender,
        limits: limits.clone(),
    };
    (intake, Events { events: receiver })
}

impl Intake {
    /// Waits for room. A message over the size limit is handed on without its bytes, to be
    /// refused like any other unreadable one.
    pub(crate) async fn take_in(
        &mut self,
        mut content: Vec<u8>,
        delivered_at: SystemTime,
        acknowledge: impl FnOnce() -> Result<(), ConnectionLost> + Send + 'static,
    ) {
        if content.len() > MAXIMUM_ENVELOPE_BYTES {
            content = Vec::new();
        }
        // The size limit is far below what the counter holds.
        let length = u32::try_from(content.len()).unwrap_or(u32::MAX);
        let room = tokio::select! {
            biased;
            () = self.events.closed() => None,
            room = self.limits.make_room(length) => room,
        };
        if let Some(room) = room {
            let envelope = Envelope::new(content, delivered_at, acknowledge, room);
            self.report(ConnectionEvent::Envelope(envelope)).await;
        }
    }

    pub(crate) async fn report(&mut self, event: ConnectionEvent) {
        // Nobody listens once the daemon has closed the connection.
        let _closed = self.events.send(event).await;
    }

    /// Never waits, because the library may call it where waiting is not allowed. A full queue
    /// ends in the same news, once the queue is drained and this end is gone.
    pub(crate) fn report_lost(&self) {
        let _queue_full_or_closed = self.events.try_send(ConnectionEvent::Lost);
    }
}

impl Events {
    pub(crate) async fn next(&mut self) -> ConnectionEvent {
        self.events.recv().await.unwrap_or(ConnectionEvent::Lost)
    }

    /// Releases the receiving end if it is waiting for room.
    pub(crate) fn close(&mut self) {
        self.events.close();
        // Messages nobody will look at give their room back.
        while self.events.try_recv().is_ok() {}
    }
}
