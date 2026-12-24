//! Removes the service. Keys and data are deleted only on the typed word, and are otherwise
//! left for root alone. Every step can be taken again.

use std::fmt::Display;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;

use sig_comm_contract::installation::InstallationRecord;
use sig_comm_core::installation::{InstallRefusal, InstallState, Known, plan_removal};
use sig_comm_core::layout::InstallPaths;

use crate::commands::{Outcome, needs_a_terminal};
use crate::machine::Machine;
use crate::service_files::{
    PRIVATE_FILE_MODE, WHEEL, hand_over, has_unfinished_upgrade, lock, read_record, remove_file,
    remove_folder, remove_program, unsafe_destination, write_record,
};
use crate::terminal::Terminal;

const DELETE: &str = "delete";
const KEEP: &str = "keep";
const AGAIN: &str = "Run `sudo sig-comm uninstall` again. It carries on where it stopped.";
const UNLINK: &str = "To finish, open Signal on the phone, go to Settings > Linked devices and \
                      remove this computer.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Data {
    Kept,
    Deleted,
}

pub fn run(paths: &InstallPaths, machine: &impl Machine, terminal: &mut impl Terminal) -> Outcome {
    if !machine.is_administrator() {
        return Outcome::refused(
            "removing needs administrator rights.",
            "Run `sudo sig-comm uninstall`.",
        );
    }
    if !terminal.is_interactive() {
        return needs_a_terminal();
    }
    let not_removed =
        |reason: &dyn Display| Outcome::refused(&reason.to_string(), "Nothing was removed.");
    // Looked at first, so that no lock file is made where nothing is installed.
    match read_record(paths) {
        Ok(Some(_)) => {}
        Ok(None) => return not_removed(&InstallRefusal::NotInstalled),
        Err(error) => return not_removed(&error),
    }
    if let Some(path) = unsafe_destination(paths, machine.administrator()) {
        return Outcome::refused(
            &format!(
                "{} is a link, is of the wrong kind or can be changed by another user.",
                path.display()
            ),
            "Nothing was removed. Look at how it came to be before going on.",
        );
    }
    // Held over the question too: what is asked about is what gets removed.
    let _held = match lock(paths) {
        Ok(held) => held,
        Err(error) => return not_removed(&error),
    };
    if has_unfinished_upgrade(paths) {
        return Outcome::refused(
            "an upgrade is unfinished. Nothing was removed.",
            "Run `sudo sig-comm upgrade --recover` first.",
        );
    }
    let record = match read_record(paths) {
        Ok(Some(record)) => record,
        Ok(None) => return not_removed(&InstallRefusal::NotInstalled),
        Err(error) => return not_removed(&error),
    };
    let found = match machine.service_account() {
        Ok(found) => found,
        Err(error) => return not_removed(&error),
    };
    let known = Known {
        state: record.state,
        service_user_id: record.service_user_id,
        is_same_program: true,
    };
    let removal = match plan_removal(Some(known), found) {
        Ok(removal) => removal,
        Err(why) => return not_removed(&why),
    };
    let Some(data) = ask(paths, machine, terminal, record.service_user_id) else {
        return Outcome::refused(
            "no choice was typed. Nothing was removed.",
            "Run `sudo sig-comm uninstall` again and type `delete` or `keep`.",
        );
    };
    if let Err(error) = remove(paths, machine, record, removal.account, data) {
        return Outcome::refused(&format!("removing stopped: {error}."), AGAIN);
    }
    // Last of all: whatever fails before this is finished by running the command again.
    match remove_program(&paths.command()) {
        Ok(()) => Outcome::Completed(removed(paths, data)),
        Err(error) => Outcome::refused(
            &format!("sig-comm is removed, but its command is not: {error}."),
            &format!("Delete {} with sudo.", paths.command().display()),
        ),
    }
}

fn ask(
    paths: &InstallPaths,
    machine: &impl Machine,
    terminal: &mut impl Terminal,
    service_user: u32,
) -> Option<Data> {
    let waiting = machine.waiting(&paths.layout(), service_user).map_or_else(
        || "What still waits cannot be told, because the daemon does not answer.".to_owned(),
        |waiting| {
            format!(
                "Messages waiting for an app: {}. Parts of messages not sent yet: {}.",
                waiting.events, waiting.unfinished_parts
            )
        },
    );
    let question = format!(
        "{waiting}\nType `{DELETE}` to delete the keys, messages and settings, or `{KEEP}` to \
         keep them for root alone: "
    );
    // A question that could not be seen gets no answer.
    terminal.write(&question).ok()?;
    match terminal.read_line()?.trim() {
        DELETE => Some(Data::Deleted),
        KEEP => Some(Data::Kept),
        _ => None,
    }
}

fn remove(
    paths: &InstallPaths,
    machine: &impl Machine,
    mut record: InstallationRecord,
    has_account: bool,
    data: Data,
) -> io::Result<()> {
    record.state = InstallState::Removing;
    write_record(machine, paths, &record)?;
    machine.stop_service()?;

    let layout = paths.layout();
    let daemon = paths.daemon();
    remove_program(&paths.start_settings())?;
    remove_program(&daemon)?;
    // What a finished upgrade left, and a hold it could not lift.
    remove_program(&paths.recovery_settings())?;
    remove_folder(&paths.upgrade_folder())?;
    remove_program(&layout.hold_marker())?;
    remove_folder(daemon.parent().unwrap_or(&daemon))?;
    remove_folder(&layout.run_folder())?;
    remove_folder(&layout.logs_folder())?;
    // What is kept has to be out of the service account's reach before the account goes.
    match data {
        Data::Kept => keep(paths, machine)?,
        Data::Deleted => {
            remove_folder(&layout.data_folder())?;
            remove_program(&layout.settings_file())?;
        }
    }
    if has_account {
        machine.remove_service_account()?;
    }
    match data {
        Data::Kept => {
            record.state = InstallState::Removed;
            write_record(machine, paths, &record)
        }
        Data::Deleted => {
            // Before the record, so that a run that stops here can still be finished.
            remove_file(&paths.lock_file())?;
            remove_program(&paths.record())?;
            remove_if_empty(paths)
        }
    }
}

fn keep(paths: &InstallPaths, machine: &impl Machine) -> io::Result<()> {
    let root = machine.administrator();
    let layout = paths.layout();
    if layout.data_folder().exists() {
        hand_over(machine, &layout.data_folder(), root, WHEEL)?;
    }
    let settings = layout.settings_file();
    if settings.exists() {
        fs::set_permissions(&settings, fs::Permissions::from_mode(PRIVATE_FILE_MODE))?;
        machine.give(&settings, root, WHEEL)?;
    }
    remove_file(&paths.base_folder().join("settings.toml.installing"))
}

/// The application folder goes too, unless someone has put something else in it.
fn remove_if_empty(paths: &InstallPaths) -> io::Result<()> {
    match fs::remove_dir(paths.base_folder()) {
        Err(error) if error.kind() != ErrorKind::DirectoryNotEmpty => Err(error),
        _ => Ok(()),
    }
}

fn removed(paths: &InstallPaths, data: Data) -> String {
    let kept = match data {
        Data::Kept => format!(
            "Keys, messages and settings are kept in {}, for root alone.\n",
            paths.base_folder().display()
        ),
        Data::Deleted => "Keys, messages and settings are deleted.\n".to_owned(),
    };
    format!("sig-comm is removed.\n{kept}{UNLINK}\n")
}
