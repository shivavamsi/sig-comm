#![forbid(unsafe_code)]

pub mod commands;
pub mod display;
pub mod machine;
pub mod messaging_session;
mod service_files;
pub mod terminal;

use std::fs;
use std::io::{self, ErrorKind, IsTerminal, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use clap::error::ErrorKind as UsageErrorKind;
use clap::{Parser, Subcommand};
use sig_comm_contract::client::{ClientError, ControlClient, connect_to_daemon};
use sig_comm_contract::rejection::Rejection;
use sig_comm_core::host::ROOT_USER;
use sig_comm_core::layout::{DEFAULT_BASE_FOLDER, InstallPaths, Layout, SERVICE_ACCOUNT};
use sig_comm_core::name::Name;
use sig_comm_core::safe_text::printable;
use sig_comm_platform::Host;
use sig_comm_platform::accounts::user_id_of;
use sig_comm_platform::awake_time::uptime_with_sleep;
use sig_comm_platform::private_files::effective_user_id;
use sig_comm_platform::terminal::show_typed_line_again;

use crate::commands::chat::AboveTyping;
use crate::commands::{
    Outcome, chat, confirm_group, inbox, install, link, list, listen, pending, reload, rename,
    send, status, trust, uninstall, untrust, upgrade, verify,
};
use crate::machine::ThisMac;
use crate::messaging_session::{APP_NAME, Failure, Session};
use crate::terminal::{StandardTerminal, Terminal};

const PROGRAM: &str = sig_comm_core::PRODUCT;
const REFUSED: u8 = 1;
const USAGE_ERROR: u8 = 2;
const NO_DAEMON: u8 = 3;

/// Administers the sig-comm daemon, and exchanges messages as the app `terminal`.
#[derive(Debug, Parser)]
#[command(name = "sig-comm", version)]
struct Arguments {
    /// Folder of a daemon that was started with --base-folder.
    #[arg(long, value_name = "PATH")]
    base_folder: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Clone, Subcommand)]
enum Command {
    #[command(flatten)]
    Admin(AdminCommand),
    #[command(flatten)]
    Messaging(MessagingCommand),
    #[command(flatten)]
    Service(ServiceCommand),
}

/// Run with administrator rights on the Mac that runs the daemon.
#[derive(Debug, Clone, Subcommand)]
enum ServiceCommand {
    /// Install the service from the folder that holds this program and sig-commd.
    Install,
    /// Replace the installed version with a newer release, or finish an interrupted upgrade.
    Upgrade {
        /// The folder of the release.
        #[arg(required_unless_present = "recover", requires = "sha256")]
        folder: Option<PathBuf>,
        /// The checksum of release.json that the release build printed.
        #[arg(long, value_name = "VALUE", requires = "folder")]
        sha256: Option<String>,
        /// Finish or undo an upgrade that was interrupted.
        #[arg(long, conflicts_with_all = ["folder", "sha256"])]
        recover: bool,
    },
    /// Remove the service, keeping or deleting its keys and data.
    Uninstall,
    /// Write the release.json of the programs in a folder, for scripts/release.sh.
    #[command(hide = true)]
    DescribeRelease { folder: PathBuf },
}

/// Run under the account that the settings give the app `terminal`.
#[derive(Debug, Clone, Subcommand)]
enum MessagingCommand {
    /// Queue one message, given here or on standard input.
    Send {
        /// The chat's name.
        alias: String,
        text: Option<String>,
    },
    /// Show what waits, then end.
    Inbox,
    /// Show what waits and what arrives, until interrupted.
    Listen,
    /// Talk in one chat: each line typed is sent, and /quit ends it.
    Chat {
        /// The chat's name.
        alias: String,
    },
}

#[derive(Debug, Clone, Subcommand)]
enum AdminCommand {
    /// Show whether the daemon is ready, and if not, what to do.
    Status,
    /// Apply a changed settings file.
    Reload,
    /// Link the daemon to a Signal account by scanning a code with its phone.
    Link,
    /// Allow a contact or a group to talk with the apps.
    Trust {
        #[command(subcommand)]
        subject: TrustSubject,
    },
    /// Approve who a message to a group reaches, after it changed.
    ConfirmGroup {
        /// The name given to the group.
        alias: String,
    },
    /// Stop allowing a contact or a group. The account does not leave the group.
    Untrust {
        /// The name given to the contact or group.
        alias: String,
    },
    /// Give a contact another name. Their approval, sessions and waiting messages stay.
    Rename {
        /// The name the contact has.
        alias: String,
        /// The name to give them.
        new_alias: String,
    },
    /// Show a safety number, and accept a changed one.
    Verify {
        /// The contact's name, or the account ID of a suspended group member.
        alias: String,
    },
    /// List who wrote and is not approved, and in which groups.
    Pending {
        /// Show the safety number of this account, to check who it is. Nothing changes.
        account_id: Option<String>,
    },
    /// List the approved contacts.
    ListContacts,
    /// List the approved groups, and suspended members who are not contacts.
    ListGroups,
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
    /// Trust a group that someone trusted wrote in.
    Group {
        /// The group ID from `pending`.
        group_id: String,
        /// The short name to know the group by.
        #[arg(long = "as", value_name = "NAME")]
        alias: String,
    },
}

pub fn run() -> ExitCode {
    let arguments = match Arguments::try_parse() {
        Ok(arguments) => arguments,
        Err(usage) => return show_usage(&usage),
    };
    match arguments.command {
        Command::Admin(command) => match administer(arguments.base_folder, command) {
            Ok(outcome) => conclude(outcome),
            Err(error) => fail(error),
        },
        Command::Service(_) if arguments.base_folder.is_some() => print(
            io::stderr(),
            "sig-comm: this command takes no --base-folder.\n",
            ExitCode::from(USAGE_ERROR),
        ),
        Command::Service(command) => conclude(manage(&command)),
        Command::Messaging(command) => match exchange(arguments.base_folder, command) {
            Ok(()) => ExitCode::SUCCESS,
            Err(failure) => report(&failure),
        },
    }
}

fn conclude(outcome: Outcome) -> ExitCode {
    match outcome {
        Outcome::Completed(text) => print(io::stdout(), &text, ExitCode::SUCCESS),
        Outcome::Refused(text) => print(io::stderr(), &text, ExitCode::from(REFUSED)),
        Outcome::NoUsableAnswer => fail(ClientError::BadAnswer),
    }
}

/// Installs, upgrades or removes the service on this Mac.
fn manage(command: &ServiceCommand) -> Outcome {
    let paths = InstallPaths::new("/");
    match command {
        ServiceCommand::Install => {
            let program = std::env::current_exe().ok();
            match program.as_deref().and_then(Path::parent) {
                Some(source) => install::run(source, &paths, &ThisMac),
                None => Outcome::NoUsableAnswer,
            }
        }
        ServiceCommand::Upgrade {
            folder: Some(folder),
            sha256: Some(sha256),
            ..
        } => upgrade::run(folder, sha256, &paths, &ThisMac),
        // The parser asks for a folder and its checksum unless `--recover` is given.
        ServiceCommand::Upgrade { .. } => upgrade::recover(&paths, &ThisMac),
        ServiceCommand::Uninstall => uninstall::run(&paths, &ThisMac, &mut StandardTerminal),
        ServiceCommand::DescribeRelease { folder } => upgrade::describe_release(folder),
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

fn administer(base_folder: Option<PathBuf>, command: AdminCommand) -> Result<Outcome, ClientError> {
    let (layout, service_user) = find_daemon(base_folder)?;
    // Every command but `status` is the administrator's, over the control socket.
    let control = || ControlClient::connect(&layout.control_socket(), service_user, &Host);
    match command {
        AdminCommand::Status => {
            match connect_to_daemon(&layout.status_socket(), service_user, &Host) {
                Ok(stream) => status::run(stream, status::ANSWER_TIME_LIMIT),
                // A daemon held by an upgrade opens no status socket. It tells root over control.
                Err(unreachable) => match control() {
                    Ok(mut client) => status::ask(&mut client),
                    Err(_) => Err(unreachable),
                },
            }
        }
        AdminCommand::Reload => reload::run(&mut control()?, &mut StandardTerminal),
        AdminCommand::Link => link::run(&mut control()?, &mut StandardTerminal),
        AdminCommand::Trust {
            subject: TrustSubject::Contact { who, alias },
        } => trust::contact(&mut control()?, &mut StandardTerminal, &who, &alias),
        AdminCommand::Trust {
            subject: TrustSubject::Group { group_id, alias },
        } => trust::group(&mut control()?, &mut StandardTerminal, &group_id, &alias),
        AdminCommand::ConfirmGroup { alias } => {
            confirm_group::run(&mut control()?, &mut StandardTerminal, &alias)
        }
        AdminCommand::Untrust { alias } => untrust::run(&mut control()?, &alias),
        AdminCommand::Rename { alias, new_alias } => {
            rename::run(&mut control()?, &alias, &new_alias)
        }
        AdminCommand::Verify { alias } => {
            verify::run(&mut control()?, &mut StandardTerminal, &alias)
        }
        AdminCommand::Pending { account_id: None } => pending::run(&mut control()?),
        AdminCommand::Pending {
            account_id: Some(account_id),
        } => pending::inspect(&mut control()?, &account_id),
        AdminCommand::ListContacts => list::contacts(&mut control()?),
        AdminCommand::ListGroups => list::groups(&mut control()?),
    }
}

fn exchange(base_folder: Option<PathBuf>, command: MessagingCommand) -> Result<(), Failure> {
    let (layout, service_user) = find_daemon(base_folder).map_err(Failure::Unreachable)?;
    let socket = layout.app_socket();
    let open = |chat: Option<&Name>| Session::open(&socket, service_user, &Host, APP_NAME, chat);
    let named = |alias: &str| Name::parse(alias).ok_or(Failure::Input("that is not a chat name"));
    let mut output = io::stdout().lock();
    match command {
        MessagingCommand::Send { alias, text } => {
            let chat = named(&alias)?;
            let text = send::text_from(text, io::stdin())?;
            let send_id = send::run(|| open(None), uptime_with_sleep, &chat, &text)?;
            writeln!(output, "queued {}", printable(&send_id))
                .and_then(|()| output.flush())
                .map_err(|_cause| Failure::Output)
        }
        MessagingCommand::Inbox => inbox::run(open(None)?, &mut output),
        MessagingCommand::Listen => listen::run(open(None)?, &mut output),
        MessagingCommand::Chat { alias } => {
            let chat = named(&alias)?;
            converse(open(Some(&chat))?, &chat, &mut output)
        }
    }
}

/// Talks in one chat. In a terminal, what arrives goes above the line being typed.
fn converse(session: Session, chat: &Name, output: &mut dyn Write) -> Result<(), Failure> {
    let mut errors = io::stderr();
    if !StandardTerminal.is_interactive() {
        return chat::run(session, chat, io::stdin(), output, &mut errors);
    }
    // Where the system cannot, Ctrl-R still shows the line.
    let show_again = || {
        let _is_shown = show_typed_line_again(Stdio::inherit());
    };
    let mut output = AboveTyping::new(output, show_again);
    if errors.is_terminal() {
        let mut errors = AboveTyping::new(errors, show_again);
        chat::run(session, chat, io::stdin(), &mut output, &mut errors)
    } else {
        chat::run(session, chat, io::stdin(), &mut output, &mut errors)
    }
}

/// Says why a messaging command failed.
fn report(failure: &Failure) -> ExitCode {
    let why = match failure {
        Failure::Unreachable(ClientError::NotPermitted) => {
            "this account may not reach sig-comm. Run it under the account of the app `terminal`."
                .to_owned()
        }
        Failure::Unreachable(error) => error.to_string(),
        Failure::Refused(refusal) => format!("refused: {}", explain(*refusal)),
        Failure::Closed => "sig-comm closed the connection. Run this under the account of the app \
                            `terminal`, and see `sig-comm status`."
            .to_owned(),
        Failure::Output => {
            "the output could not be written. What was not shown is still waiting.".to_owned()
        }
        Failure::Input(why) => (*why).to_owned(),
        Failure::NotAllSent => "not every line was sent.".to_owned(),
        Failure::Unknown => {
            "the answer was lost, so the outcome is unknown. It may have been sent. It was not \
             repeated."
                .to_owned()
        }
    };
    let status = match failure {
        Failure::Unreachable(ClientError::NotPermitted) => REFUSED,
        Failure::Unreachable(_) => NO_DAEMON,
        _ => REFUSED,
    };
    print(
        io::stderr(),
        &format!("{PROGRAM}: {why}\n"),
        ExitCode::from(status),
    )
}

/// What a refusal means to the person at the terminal.
const fn explain(refusal: Rejection) -> &'static str {
    match refusal {
        Rejection::DeniedChat => {
            "that is not a chat of the terminal. The administrator assigns chats in the settings."
        }
        Rejection::AlreadyConnected => {
            "Another messaging command is running. Only one can at a time."
        }
        Rejection::WrongApp => "this account is not the one of the app `terminal`.",
        Rejection::Capacity => "too much is waiting. Run `sig-comm inbox` to clear the results.",
        Rejection::TextEmpty => "there is no text to send.",
        Rejection::TextTooLong => "the text is too long to send.",
        Rejection::TimerActive => {
            "the chat has a disappearing message timer. Turn it off in Signal."
        }
        Rejection::TimerUnknown => {
            "it is not yet known whether the chat has a disappearing message timer. A message from \
             the contact settles it."
        }
        other => other.reason(),
    }
}

/// The daemon's folder and account. The account is the installed one, or for a chosen folder
/// whoever owns its run folder.
///
/// # Errors
/// Fails when the installed account or the chosen folder's owner cannot be found.
pub fn find_daemon(base_folder: Option<PathBuf>) -> Result<(Layout, u32), ClientError> {
    Ok(match base_folder {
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
    })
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
