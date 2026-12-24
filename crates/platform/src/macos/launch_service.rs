//! Starting and stopping the service through launchd.

use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

use crate::command::{exit_code_of, succeeds};

const SERVICE_COMMAND: &str = "/bin/launchctl";
const TIME_LIMIT: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(500);
/// Longer than launchd gives a service to stop.
const STOP_LOOKS: u32 = 40;
const START_ATTEMPTS: u32 = 5;
/// What `launchctl print` ends with for a service it does not have. It ends with 0 for one it has.
const NO_SUCH_SERVICE: i32 = 113;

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
/// Fails when the service stays, or when launchd does not say whether it is still there.
pub fn stop(label: &str) -> io::Result<()> {
    stop_through(label, |arguments| {
        exit_code_of(Path::new(SERVICE_COMMAND), arguments, TIME_LIMIT)
    })
}

/// `stop`, with `launchctl` answering in place of launchd's command.
///
/// # Errors
/// As `stop` does.
pub fn stop_through(label: &str, launchctl: impl Fn(&[&str]) -> Option<i32>) -> io::Result<()> {
    let service = format!("system/{label}");
    // A question that failed says nothing, so it never passes for "gone": data would be copied or
    // removed while the service still wrote to it.
    let is_loaded = || match launchctl(&["print", &service]) {
        Some(0) => Ok(true),
        Some(NO_SUCH_SERVICE) => Ok(false),
        _ => Err(io::Error::other(
            "launchd did not say whether the service is running",
        )),
    };
    if !is_loaded()? {
        return Ok(());
    }
    // What came of it is seen below.
    let _asked = launchctl(&["bootout", &service]);
    for _ in 0..STOP_LOOKS {
        if !is_loaded()? {
            return Ok(());
        }
        thread::sleep(PAUSE);
    }
    Err(io::Error::other("the service did not stop"))
}

fn run(arguments: &[&str]) -> bool {
    succeeds(Path::new(SERVICE_COMMAND), arguments, TIME_LIMIT)
}
