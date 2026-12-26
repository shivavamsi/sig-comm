//! A test client for one chat, as the app named `agent`, for a person trying sig-comm with an
//! app of their own in mind. See docs/app-guide.md. It keeps nothing and never repeats a send.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use sig_comm_cli::commands::listen;
use sig_comm_cli::find_daemon;
use sig_comm_cli::messaging_session::{Failure, Session};
use sig_comm_contract::request::Request;
use sig_comm_contract::response::Accepted;
use sig_comm_core::name::Name;
use sig_comm_core::safe_text::printable;
use sig_comm_platform::Host;

const APP_NAME: &str = "agent";

/// Reads one chat, or sends one text to it, as the app `agent`.
#[derive(Debug, Parser)]
#[command(name = "agent", version)]
struct Arguments {
    /// Keep reading until Ctrl-C.
    #[arg(long, conflicts_with = "text")]
    listen: bool,
    /// Folder of a daemon that was started with --base-folder.
    #[arg(long, value_name = "PATH")]
    base_folder: Option<PathBuf>,
    /// The chat's name in the settings.
    chat: String,
    /// What to send. Without it, what waits is printed.
    text: Option<String>,
}

fn say(output: &mut dyn Write, line: &str) -> Result<(), Failure> {
    writeln!(output, "{line}").map_err(|_cause| Failure::Output)
}

fn run(arguments: Arguments, output: &mut dyn Write) -> Result<(), Failure> {
    let chat = Name::parse(&arguments.chat).ok_or(Failure::Input("that is not a chat name"))?;
    let (layout, service_user) =
        find_daemon(arguments.base_folder).map_err(Failure::Unreachable)?;
    // Connects only to a socket that the service account owns and is listening on.
    let socket = layout.app_socket();
    let mut session = Session::open(&socket, service_user, &Host, APP_NAME, Some(&chat))?;
    if let Some(text) = arguments.text {
        // What waits is left for the next run.
        let request = session.send_request(&chat, &text)?;
        let accepted: Accepted = session.ask(Request::Send(request))?;
        return say(output, &format!("queued {}", printable(&accepted.send_id)));
    }
    session.replay(output)?;
    if arguments.listen {
        say(
            output,
            &format!("Listening for {chat}. Press Ctrl-C to stop."),
        )?;
        return listen::run(session, output);
    }
    say(output, "Inbox complete.")
}

fn main() -> ExitCode {
    let Err(failure) = run(Arguments::parse(), &mut io::stdout().lock()) else {
        return ExitCode::SUCCESS;
    };
    let why = match failure {
        Failure::Unreachable(error) => error.to_string(),
        Failure::Refused(refusal) => format!("refused: {}", refusal.reason()),
        Failure::Input(why) => why.to_owned(),
        Failure::Output => "the output could not be written".to_owned(),
        Failure::Closed | Failure::Unknown | Failure::NotAllSent => {
            "sig-comm closed the connection. A text just given may have been sent.".to_owned()
        }
    };
    // The exit status says it failed even when this cannot be written.
    let _unwritten = writeln!(io::stderr(), "agent: {why}");
    ExitCode::FAILURE
}
