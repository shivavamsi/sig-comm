#![forbid(unsafe_code)]

mod app_connection;
pub mod app_socket;
pub mod connection_task;
pub mod control_socket;
mod group_lookups;
mod handover;
pub mod held_start;
pub mod instance_lock;
pub mod link_session;
pub mod log_files;
pub mod panic_hook;
mod receiving;
mod sending;
pub mod serve;
pub mod settings_file;
pub mod shutdown;
pub mod state;
pub mod state_thread;
mod status_socket;
mod trust_commands;
mod upkeep;
pub mod watchdog;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use sig_comm_core::health::Warnings;
use sig_comm_core::layout::{DEFAULT_BASE_FOLDER, Layout};
use sig_comm_core::progress::{PROGRESS_INTERVAL, STALL_LIMIT};
use sig_comm_platform::Host;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_platform::private_files::{effective_user_id, prepare_private_folder};
use sig_comm_signal::connection::SignalNetwork;

use crate::serve::Surroundings;
use crate::shutdown::run_until_stopped;

const PROGRAM: &str = "sig-commd";
const USAGE_ERROR: u8 = 2;

pub fn run() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match arguments.as_slice() {
        [flag] if flag == "--version" => {
            let version = format!("{PROGRAM} {}", sig_comm_core::VERSION);
            print_line(io::stdout(), &version, ExitCode::SUCCESS)
        }
        [] => run_daemon(Path::new(DEFAULT_BASE_FOLDER)),
        [flag, folder] if flag == "--base-folder" && Path::new(folder).is_absolute() => {
            run_daemon(Path::new(folder))
        }
        _ => {
            let usage = format!("usage: {PROGRAM} [--base-folder <absolute path>] | --version");
            print_line(io::stderr(), &usage, ExitCode::from(USAGE_ERROR))
        }
    }
}

fn run_daemon(base_folder: &Path) -> ExitCode {
    panic_hook::install();
    let layout = Layout::new(base_folder);
    let mut warnings = start_log(&layout);
    // Its age counts from when Signal published it, not from when this program was built.
    warnings.record_release(sig_comm_signal::release::LIBSIGNAL.published());
    let surroundings = || Surroundings {
        signal: SignalNetwork::new(),
        host: Arc::new(Host),
        clock: Arc::new(SystemClock::new()),
    };
    if let Err(error) = watchdog::watch(PROGRESS_INTERVAL, STALL_LIMIT, watchdog::end_the_process) {
        let line = format!("{PROGRAM}: {error}");
        return print_line(io::stderr(), &line, ExitCode::FAILURE);
    }
    let served = run_until_stopped(layout, surroundings, warnings, || {});
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let line = format!("{PROGRAM}: {error}");
            print_line(io::stderr(), &line, ExitCode::FAILURE)
        }
    }
}

/// A log that cannot be used is reported in the status and does not stop the daemon.
fn start_log(layout: &Layout) -> Warnings {
    let owner = effective_user_id();
    let folder = layout.logs_folder();
    let installed =
        prepare_private_folder(&folder, owner).and_then(|()| log_files::install(&folder, owner));
    let mut warnings = Warnings::default();
    if installed.is_err() {
        warnings.record_logs_unavailable();
    }
    warnings
}

fn print_line(mut stream: impl Write, line: &str, status: ExitCode) -> ExitCode {
    match writeln!(stream, "{line}") {
        Ok(()) => status,
        Err(_) => ExitCode::FAILURE,
    }
}
