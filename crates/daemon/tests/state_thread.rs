use std::sync::mpsc;
use std::time::Duration;

use sig_comm_core::limits::STATE_QUEUE_LENGTH;
use sig_comm_daemon::state_thread::{Busy, StateQueue, Worker};

/// Waits at a gate before its first command, then records every command it handles.
struct Recorder {
    gate: Option<mpsc::Receiver<()>>,
    started: mpsc::Sender<()>,
    handled: mpsc::Sender<usize>,
}

impl Worker for Recorder {
    type Command = usize;

    fn handle(&mut self, command: usize) {
        if let Some(gate) = self.gate.take() {
            self.started.send(()).expect("announced");
            gate.recv().expect("opened");
        }
        self.handled.send(command).expect("recorded");
    }
}

struct Stalled {
    queue: StateQueue<usize>,
    open: mpsc::Sender<()>,
    handled: mpsc::Receiver<usize>,
}

/// A queue whose worker holds command 0 until the gate opens.
fn stalled() -> Stalled {
    let (open, gate) = mpsc::channel();
    let (started, has_started) = mpsc::channel();
    let (record, handled) = mpsc::channel();
    let (queue, _thread) = StateQueue::start(Recorder {
        gate: Some(gate),
        started,
        handled: record,
    })
    .expect("a thread");
    queue.submit(0).expect("taken");
    has_started.recv().expect("the worker is busy");
    Stalled {
        queue,
        open,
        handled,
    }
}

fn next(handled: &mpsc::Receiver<usize>) -> usize {
    handled
        .recv_timeout(Duration::from_secs(5))
        .expect("handled")
}

#[test]
fn keeps_sixty_four_commands_waiting_and_refuses_the_next() {
    let Stalled {
        queue,
        open,
        handled,
    } = stalled();
    for command in 1..=STATE_QUEUE_LENGTH {
        assert_eq!(queue.submit(command), Ok(()), "{command}");
    }
    assert_eq!(queue.submit(1_000), Err(Busy));

    open.send(()).expect("opened");

    for command in 0..=STATE_QUEUE_LENGTH {
        assert_eq!(next(&handled), command);
    }
    assert!(handled.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn holds_a_place_for_a_completion_while_the_queue_is_full() {
    let Stalled {
        queue,
        open,
        handled,
    } = stalled();
    let place = queue.reserve().expect("a place");
    for command in 1..STATE_QUEUE_LENGTH {
        queue.submit(command).expect("queued");
    }
    assert_eq!(queue.submit(1_000), Err(Busy));
    assert_eq!(queue.reserve().err(), Some(Busy));

    place.send(STATE_QUEUE_LENGTH);
    open.send(()).expect("opened");

    let all: Vec<usize> = (0..=STATE_QUEUE_LENGTH).map(|_| next(&handled)).collect();
    assert!(all.contains(&STATE_QUEUE_LENGTH), "the completion was lost");
}

#[test]
fn finishes_admitted_commands_after_everyone_has_stopped_waiting() {
    let Stalled {
        queue,
        open,
        handled,
    } = stalled();
    queue.submit(1).expect("queued");
    drop(queue);
    open.send(()).expect("opened");
    assert_eq!([next(&handled), next(&handled)], [0, 1]);
}
