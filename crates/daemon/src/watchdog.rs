//! Ends a daemon whose main or state thread has stopped moving, so that the service manager
//! starts it again. The watching thread does nothing else, so little can stop it too.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use sig_comm_core::clock::Clock;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::progress::Watch;
use sig_comm_platform::awake_time::SystemClock;

use crate::log_files::record;

/// What the log gets to record the stall.
const LAST_LOG_TIME: Duration = Duration::from_millis(200);

/// How often each thread has moved. One daemon runs in a process.
static MAIN_MOVES: AtomicU64 = AtomicU64::new(0);
static STATE_MOVES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn main_moved() {
    MAIN_MOVES.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn state_moved() {
    STATE_MOVES.fetch_add(1, Ordering::Relaxed);
}

/// Looks every `interval`, and calls `end` once a thread has not moved for `limit` of awake time.
///
/// # Errors
/// Fails when no thread can be started.
pub fn watch(
    interval: Duration,
    limit: Duration,
    end: impl FnOnce() + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("watchdog".to_owned())
        .spawn(move || {
            let clock = SystemClock::new();
            let mut watch = Watch::new(clock.awake(), limit);
            loop {
                thread::sleep(interval);
                let moves = [&MAIN_MOVES, &STATE_MOVES].map(|moves| moves.load(Ordering::Relaxed));
                if watch.is_stalled(clock.awake(), moves) {
                    break;
                }
            }
            end();
        })?;
    Ok(())
}

/// Ends the process however stuck it is.
pub fn end_the_process() {
    // The log may be what is stuck, so it is written aside and not waited for.
    let _unrecorded = thread::Builder::new().spawn(|| record(LogEvent::Stalled));
    thread::sleep(LAST_LOG_TIME);
    // `exit` would run handlers that a stuck thread could block.
    std::process::abort();
}
