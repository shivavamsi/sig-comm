#![forbid(unsafe_code)]

use std::io::{self, Write};
use std::process::ExitCode;

const PROGRAM: &str = sig_comm_core::PRODUCT;
const USAGE_ERROR: u8 = 2;

pub fn run() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments == ["--version"] {
        let version = format!("{PROGRAM} {}", sig_comm_core::VERSION);
        print_line(io::stdout(), &version, ExitCode::SUCCESS)
    } else {
        let usage = format!("usage: {PROGRAM} --version");
        print_line(io::stderr(), &usage, ExitCode::from(USAGE_ERROR))
    }
}

fn print_line(mut stream: impl Write, line: &str, status: ExitCode) -> ExitCode {
    match writeln!(stream, "{line}") {
        Ok(()) => status,
        Err(_) => ExitCode::FAILURE,
    }
}
