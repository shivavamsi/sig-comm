#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    sig_comm_daemon::run()
}
