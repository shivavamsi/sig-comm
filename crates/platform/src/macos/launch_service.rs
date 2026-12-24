//! Starting and stopping the service through launchd.

use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::command::succeeds;

const SERVICE_COMMAND: &str = "/bin/launchctl";
const TIME_LIMIT: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(500);
/// Longer than launchd gives a service to stop.
const STOP_LOOKS: u32 = 40;
const START_ATTEMPTS: u32 = 5;

/// Loads the service from its start settings, anew if it was loaded.
///
/// # Errors
/// Fails when launchd does not take it.
pub fn start(label: &str, start_settings: &Path) -> io::Result<()> {
    stop(label)?;
    let path = start_settings
        .to_str()
        .ok_or_else(|| io::Error::other("the start settings have no usable path"))?;
    // Undoes an earlier `launchctl disable`, which would outlast a reinstall.
    let _enabled_already = run(&["enable", &format!("system/{label}")]);
    for _ in 0..START_ATTEMPTS {
        if run(&["bootstrap", "system", path]) {
            return Ok(());
        }
        // launchd can refuse for a moment after it has let a service go.
        thread::sleep(PAUSE);
    }
    Err(io::Error::other("launchd did not load the service"))
}

/// Unloads the service and waits until it is gone. Nothing to do when it is not loaded.
///
/// # Errors
/// Fails when the service stays.
pub fn stop(label: &str) -> io::Result<()> {
    let service = format!("system/{label}");
    if !run(&["print", &service]) {
        return Ok(());
    }
    // What came of it is seen below.
    let _asked = run(&["bootout", &service]);
    for _ in 0..STOP_LOOKS {
        if !run(&["print", &service]) {
            return Ok(());
        }
        thread::sleep(PAUSE);
    }
    Err(io::Error::other("the service did not stop"))
}

fn run(arguments: &[&str]) -> bool {
    succeeds(Path::new(SERVICE_COMMAND), arguments, TIME_LIMIT)
}
