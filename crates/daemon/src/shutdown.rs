//! Stops on SIGTERM or SIGINT within a bounded time, whatever is stuck. What was committed is
//! already on the disk, so ending the process then loses nothing.

use std::io;
use std::thread;
use std::time::Duration;

use sig_comm_core::health::Warnings;
use sig_comm_core::layout::Layout;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::signal_service::SignalService;
use tokio::signal::unix::{SignalKind, signal};

use crate::log_files::record;
use crate::serve::{Surroundings, serve};

/// Leaves a margin within the five seconds a stop may take.
const STOP_TIME_LIMIT: Duration = Duration::from_secs(4);
/// What the log gets to record that the stop was forced.
const LAST_LOG_TIME: Duration = Duration::from_millis(200);

fn end_the_process_after(limit: Duration) {
    let limited = thread::Builder::new().spawn(move || {
        thread::sleep(limit);
        // The log may be what is stuck, so it is written aside and not waited for.
        let _unrecorded = thread::Builder::new().spawn(|| record(LogEvent::StopForced));
        thread::sleep(LAST_LOG_TIME);
        #[expect(clippy::exit, reason = "something is stuck and cannot be waited for")]
        std::process::exit(1);
    });
    // Without the thread the service manager's own limit still applies.
    let _unlimited = limited;
}

/// Serves until the process is asked to stop.
///
/// # Errors
/// Fails when the daemon cannot start.
pub fn run_until_stopped<Signal: SignalService>(
    layout: Layout,
    surroundings: impl FnOnce() -> Surroundings<Signal>,
    warnings: Warnings,
    on_ready: impl FnOnce(),
) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let served = runtime.block_on(async {
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        let stop = async {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = interrupt.recv() => {}
            }
            end_the_process_after(STOP_TIME_LIMIT);
        };
        serve(layout, surroundings(), warnings, on_ready, stop)
            .await
            .map_err(io::Error::other)
    });
    // Work still running on other threads, such as a name lookup, must not delay the exit.
    runtime.shutdown_background();
    served
}
