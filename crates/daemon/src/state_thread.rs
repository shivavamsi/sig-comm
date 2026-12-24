//! One thread owns the state. Commands wait in a bounded queue and are handled one at a time, each
//! to its end, whether or not anyone still waits for the result.

use std::io;
use std::thread::{self, JoinHandle};

use sig_comm_core::limits::STATE_QUEUE_LENGTH;
use tokio::sync::mpsc;

use crate::watchdog;

pub trait Worker: Send + 'static {
    type Command: Send + 'static;

    fn handle(&mut self, command: Self::Command);
}

/// The queue has no room, or the daemon is stopping. Nothing was accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Busy;

#[derive(Debug)]
pub struct StateQueue<Command> {
    sender: mpsc::Sender<Command>,
}

impl<Command> Clone for StateQueue<Command> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

/// A queue handle that does not keep the state thread running.
#[derive(Debug)]
pub struct WeakStateQueue<Command> {
    sender: mpsc::WeakSender<Command>,
}

impl<Command> Clone for WeakStateQueue<Command> {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
        }
    }
}

/// Room held in the queue, so that a result can always be delivered.
#[derive(Debug)]
pub struct Place<'queue, Command>(mpsc::Permit<'queue, Command>);

impl<Command> Place<'_, Command> {
    pub fn send(self, command: Command) {
        self.0.send(command);
    }
}

impl<Command: Send + 'static> StateQueue<Command> {
    /// The thread ends once every handle to the queue is gone and the queue is empty.
    ///
    /// # Errors
    /// Fails when no thread can be started.
    pub fn start<Owner>(mut worker: Owner) -> io::Result<(Self, JoinHandle<()>)>
    where
        Owner: Worker<Command = Command>,
    {
        let (sender, mut receiver) = mpsc::channel(STATE_QUEUE_LENGTH);
        let thread = thread::Builder::new()
            .name("state".to_owned())
            .spawn(move || {
                while let Some(command) = receiver.blocking_recv() {
                    worker.handle(command);
                    watchdog::state_moved();
                }
            })?;
        Ok((Self { sender }, thread))
    }

    /// # Errors
    /// Refuses at once, without waiting, when there is no room.
    pub fn submit(&self, command: Command) -> Result<(), Busy> {
        self.sender
            .try_send(command)
            .map_err(|_full_or_closed| Busy)
    }

    /// Waits for room. The command is dropped only when the daemon is stopping.
    pub async fn submit_waiting(&self, command: Command) {
        let _stopping = self.sender.send(command).await;
    }

    /// # Errors
    /// Refuses when there is no room.
    pub fn reserve(&self) -> Result<Place<'_, Command>, Busy> {
        self.sender
            .try_reserve()
            .map(Place)
            .map_err(|_full_or_closed| Busy)
    }

    #[must_use]
    pub fn downgrade(&self) -> WeakStateQueue<Command> {
        WeakStateQueue {
            sender: self.sender.downgrade(),
        }
    }
}

impl<Command> WeakStateQueue<Command> {
    /// Waits for room, and drops the command if the daemon is stopping. Never call it from the
    /// thread that serves connections.
    pub fn submit_when_room(&self, command: Command) {
        if let Some(sender) = self.sender.upgrade() {
            let _stopping = sender.blocking_send(command);
        }
    }
}
