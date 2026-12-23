#![forbid(unsafe_code)]

pub mod commands;
pub mod terminal;

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind as UsageErrorKind;
use clap::{Parser, Subcommand};
use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::layout::{DEFAULT_BASE_FOLDER, Layout, SERVICE_ACCOUNT};
use sig_comm_platform::Host;
use sig_comm_platform::accounts::user_id_of;
use sig_comm_platform::private_files::effective_user_id;

use crate::commands::{Outcome, link, list, pending, reload, status, trust, untrust, verify};
use crate::terminal::StandardTerminal;

const PROGRAM: &str = sig_comm_core::PRODUCT;
const REFUSED: u8 = 1;
const USAGE_ERROR: u8 = 2;
const NO_DAEMON: u8 = 3;

/// Administers the sig-comm daemon.
#[derive(Debug, Parser)]
#[command(name = "sig-comm", version)]
struct Arguments {
    /// Folder of a daemon that was started with --base-folder.
    #[arg(long, value_name = "PATH")]
    base_folder: Option<PathBuf>,
    #[command(subcommand)]
    command: AdminCommand,
}

#[derive(Debug, Clone, Subcommand)]
enum AdminCommand {
    /// Show whether the daemon is ready, and if not, what to do.
    Status,
    /// Apply a changed settings file.
    Reload,
    /// Link the daemon to a Signal account by scanning a code with its phone.
    Link,
    /// Allow a contact to talk with the apps.
    Trust {
        #[command(subcommand)]
        subject: TrustSubject,
    },
    /// Stop allowing a contact.
    Untrust {
        /// The name given to the contact.
        alias: String,
    },
    /// Show a contact's safety number, and accept a changed one.
    Verify {
        /// The name given to the contact.
        alias: String,
    },
    /// List who wrote and is not approved.
    Pending,
    /// List the approved contacts.
    List,
}

#[derive(Debug, Clone, Subcommand)]
enum TrustSubject {
    /// Trust the account that wrote, or learn how to from a phone number.
    Contact {
        /// The account ID from `pending`, or a number such as +14155550123.
        who: String,
        /// The short name to know the contact by.
        #[arg(long = "as", value_name = "NAME")]
        alias: String,
    },
}

pub fn run() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(usage) => return show_usage(&usage),
    };
    let outcome = connect(arguments.base_folder).and_then(|mut client| match arguments.command {
        AdminCommand::Status => status::run(&mut client),
        AdminCommand::Reload => reload::run(&mut client),
        AdminCommand::Link => link::run(&mut client, &mut StandardTerminal),
        AdminCommand::Trust {
            subject: TrustSubject::Contact { who, alias },
        } => trust::contact(&mut client, &mut StandardTerminal, &who, &alias),
        AdminCommand::Untrust { alias } => untrust::run(&mut client, &alias),
        AdminCommand::Verify { alias } => verify::run(&mut client, &mut StandardTerminal, &alias),
        AdminCommand::Pending => pending::run(&mut client),
        AdminCommand::List => list::run(&mut client),
    });
    match outcome {
        Ok(Outcome::Completed(text)) => print(io::stdout(), &text, ExitCode::SUCCESS),
        Ok(Outcome::Refused(text)) => print(io::stderr(), &text, ExitCode::from(REFUSED)),
        Ok(Outcome::NoUsableAnswer) => fail(ClientError::BadAnswer),
        Err(error) => fail(error),
    }
}

/// Help and the version are printed by request, everything else is a mistake in the command.
fn show_usage(usage: &clap::Error) -> ExitCode {
    let text = usage.to_string();
    match usage.kind() {
        UsageErrorKind::DisplayHelp | UsageErrorKind::DisplayVersion => {
            print(io::stdout(), &text, ExitCode::SUCCESS)
        }
        _ => print(io::stderr(), &text, ExitCode::from(USAGE_ERROR)),
    }
}

/// The daemon's account is the installed one, or for a chosen folder whoever owns its run folder.
fn connect(base_folder: Option<PathBuf>) -> Result<ControlClient, ClientError> {
    let (layout, service_user) = match base_folder {
        Some(folder) => {
            let layout = Layout::new(folder);
            let owner = fs::metadata(layout.run_folder()).map_err(|error| {
                if error.kind() == ErrorKind::PermissionDenied {
                    ClientError::NotPermitted
                } else {
                    ClientError::Unreachable
                }
            })?;
            (layout, owner.uid())
        }
        None => (
            Layout::new(DEFAULT_BASE_FOLDER),
            user_id_of(SERVICE_ACCOUNT).ok_or(ClientError::Unreachable)?,
        ),
    };
    ControlClient::connect(&layout.control_socket(), service_user, &Host)
}

fn fail(error: ClientError) -> ExitCode {
    let status = match error {
        ClientError::NotPermitted => REFUSED,
        ClientError::Unreachable | ClientError::NotTheDaemon | ClientError::BadAnswer => NO_DAEMON,
    };
    let mut text = format!("{PROGRAM}: {error}\n");
    // The daemon closes on anyone but root without a word, so that is the likely cause.
    if error == ClientError::BadAnswer && effective_user_id() != ROOT_USER {
        text.push_str("Administrator commands need sudo.\n");
    }
    print(io::stderr(), &text, ExitCode::from(status))
}

fn print(mut stream: impl Write, text: &str, status: ExitCode) -> ExitCode {
    match stream.write_all(text.as_bytes()) {
        Ok(()) => status,
        Err(_) => ExitCode::FAILURE,
    }
}
