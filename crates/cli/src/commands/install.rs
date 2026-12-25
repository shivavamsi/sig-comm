//! Installs the daemon as a macOS service. Every step can be taken again, so running the command
//! again finishes what an interrupted run began.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use sig_comm_contract::installation::InstallationRecord;
use sig_comm_core::installation::{
    FoundAccount, InstallState, Known, SERVICE_IDS, System, plan_install,
};
use sig_comm_core::layout::InstallPaths;
use sig_comm_core::upgrade::DATA_LAYOUTS;

use crate::commands::Outcome;
use crate::machine::Machine;
use crate::service_files::{
    COMMAND_PROGRAM, DAEMON_PROGRAM, PRIVATE_FOLDER_MODE, PROGRAM_MODE, PUBLIC_FILE_MODE,
    SETTINGS_MODE, WHEEL, ensure_folder, ensure_shared_folder, hand_over, has_unfinished_upgrade,
    lock, ordinary_file, read_record, sha256_hex, unsafe_destination, write_file, write_record,
};

const START_SETTINGS: &[u8] = include_bytes!("../../../../packaging/com.sig-comm.daemon.plist");
const STATUS_TIME_LIMIT: Duration = Duration::from_secs(30);
const STATUS_INTERVAL: Duration = Duration::from_millis(500);
const AGAIN: &str = "Run `sudo sig-comm install` again. It carries on where it stopped.";
const NOTHING_CHANGED: &str = "Nothing was changed.";

/// What is to be installed, decided before anything is changed.
struct Plan {
    daemon: Vec<u8>,
    command: Vec<u8>,
    record: InstallationRecord,
}

pub fn run(source: &Path, paths: &InstallPaths, machine: &impl Machine) -> Outcome {
    // Looked at once before anything is made, so that a refusal changes nothing.
    if let Err(refusal) = preflight(source, paths, machine) {
        return refusal;
    }
    let held = ensure_shared_folder(&paths.base_folder()).and_then(|()| lock(paths));
    let _held = match held {
        Ok(held) => held,
        Err(error) => return Outcome::refused(&format!("{error}."), NOTHING_CHANGED),
    };
    // And again now that no other command can change what was seen.
    let plan = match preflight(source, paths, machine) {
        Ok(plan) => plan,
        Err(refusal) => return refusal,
    };
    let service_user = plan.record.service_user_id;
    match carry_out(plan, paths, machine) {
        Ok(()) => wait_for_service(paths, machine, service_user),
        Err(error) => Outcome::refused(&format!("installing stopped: {error}."), AGAIN),
    }
}

/// Looks at everything that could make installing unsafe. Nothing is changed here.
fn preflight(source: &Path, paths: &InstallPaths, machine: &impl Machine) -> Result<Plan, Outcome> {
    let refuse = |reason: &str, next_step: &str| Outcome::refused(reason, next_step);
    if !machine.is_administrator() {
        return Err(refuse(
            "installing needs administrator rights.",
            "Run `sudo ./sig-comm install` from the folder that holds both programs.",
        ));
    }
    if !machine.system().is_some_and(System::is_supported) {
        return Err(refuse(
            "sig-comm runs as a service only on macOS 27.0 or newer on Apple Silicon.",
            NOTHING_CHANGED,
        ));
    }
    let (Some(daemon), Some(command)) = (
        ordinary_file(&source.join(DAEMON_PROGRAM)),
        ordinary_file(&source.join(COMMAND_PROGRAM)),
    ) else {
        return Err(refuse(
            "the programs to install are not both here as ordinary files.",
            "Run `sudo ./sig-comm install` from a folder that holds sig-comm and sig-commd.",
        ));
    };
    if let Some(path) = unsafe_destination(paths, machine.administrator()) {
        return Err(refuse(
            &format!(
                "{} is a link, is of the wrong kind or can be changed by another user.",
                path.display()
            ),
            "Nothing was changed. Make it safe or move it away, then run install again.",
        ));
    }
    if has_unfinished_upgrade(paths) {
        return Err(refuse(
            "an upgrade is unfinished.",
            "Run `sudo sig-comm upgrade --recover` first.",
        ));
    }
    let unreadable = |error: io::Error| refuse(&format!("{error}."), NOTHING_CHANGED);
    let recorded = read_record(paths).map_err(unreadable)?;
    let found = machine.service_account().map_err(unreadable)?;
    let daemon_sha256 = sha256_hex(&daemon);
    let command_sha256 = sha256_hex(&command);
    let known = recorded.as_ref().map(|record| Known {
        state: record.state,
        service_user_id: record.service_user_id,
        is_same_program: record.daemon_sha256 == daemon_sha256
            && record.command_sha256 == command_sha256,
    });
    let recorded_id =
        plan_install(known, found).map_err(|why| refuse(&why.to_string(), NOTHING_CHANGED))?;
    let was_installed = known.is_some_and(|known| known.state != InstallState::Removed);
    let layout = paths.layout();
    let programs = [paths.command(), paths.daemon(), paths.start_settings()]
        .into_iter()
        .filter(|_| !was_installed);
    // The record is written before these are made and stays with kept data.
    let folders = [
        layout.data_folder(),
        layout.logs_folder(),
        layout.run_folder(),
    ]
    .into_iter()
    .filter(|_| known.is_none());
    let foreign = programs.chain(folders).find(|path| path.exists());
    if let Some(path) = foreign {
        return Err(refuse(
            &format!(
                "{} is there and sig-comm did not put it there.",
                path.display()
            ),
            "Nothing was changed. Move it away, then run install again.",
        ));
    }
    let service_user_id = service_id(recorded_id, found, machine)?;
    // Staying `installed` through a repeated run keeps another version out, should it stop.
    let is_installed = known.is_some_and(|known| known.state == InstallState::Installed);
    let state = if is_installed {
        InstallState::Installed
    } else {
        InstallState::Installing
    };
    Ok(Plan {
        record: InstallationRecord {
            state,
            version: sig_comm_core::VERSION.to_owned(),
            data_layout: DATA_LAYOUTS.writes,
            service_user_id,
            daemon_sha256,
            command_sha256,
        },
        daemon,
        command,
    })
}

/// The ID the service's account has or is to get.
fn service_id(
    recorded: Option<u32>,
    found: FoundAccount,
    machine: &impl Machine,
) -> Result<u32, Outcome> {
    let unreadable = |error: io::Error| Outcome::refused(&format!("{error}."), NOTHING_CHANGED);
    let is_account_there = found.user_id.is_some() || found.group_id.is_some();
    // A missing half is made anew with the recorded number, which others may have taken since.
    if let Some(id) = recorded
        && is_account_there
        && ((found.user_id.is_none() && !machine.is_free_user_id(id).map_err(unreadable)?)
            || (found.group_id.is_none() && !machine.is_free_group_id(id).map_err(unreadable)?))
    {
        return Err(Outcome::refused(
            &format!("another user or group now has ID {id}, which the service's account had."),
            "Nothing was changed. Run `sudo sig-comm uninstall`, type `keep`, then install again.",
        ));
    }
    choose_id(recorded, is_account_there, machine)
        .map_err(unreadable)?
        .ok_or_else(|| {
            Outcome::refused(
                "no account ID between 450 and 499 is free.",
                NOTHING_CHANGED,
            )
        })
}

/// The recorded ID while it is still ours to use, and otherwise the first free one.
fn choose_id(
    recorded: Option<u32>,
    is_account_there: bool,
    machine: &impl Machine,
) -> io::Result<Option<u32>> {
    if let Some(id) = recorded
        && (is_account_there || is_free_id(machine, id)?)
    {
        return Ok(Some(id));
    }
    for id in SERVICE_IDS {
        if is_free_id(machine, id)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn is_free_id(machine: &impl Machine, id: u32) -> io::Result<bool> {
    Ok(machine.is_free_user_id(id)? && machine.is_free_group_id(id)?)
}

fn carry_out(mut plan: Plan, paths: &InstallPaths, machine: &impl Machine) -> io::Result<()> {
    let root = machine.administrator();
    let service = plan.record.service_user_id;
    let layout = paths.layout();

    // Nothing may run while its files are replaced and its data changes hands.
    machine.stop_service()?;
    ensure_folder(machine, &paths.base_folder(), PROGRAM_MODE, root, WHEEL)?;
    // Written before the account is made, so that a repeated run knows the account as its own.
    write_record(machine, paths, &plan.record)?;
    machine.create_service_account(service)?;

    let daemon = paths.daemon();
    let bin = daemon.parent().unwrap_or(&daemon);
    ensure_folder(machine, bin, PROGRAM_MODE, root, WHEEL)?;
    for folder in [layout.logs_folder(), layout.run_folder()] {
        ensure_folder(machine, &folder, PRIVATE_FOLDER_MODE, service, service)?;
    }
    let data = layout.data_folder();
    ensure_folder(machine, &data, PRIVATE_FOLDER_MODE, service, service)?;
    // Data that an earlier removal kept belongs to root until now.
    hand_over(machine, &data, service, service)?;

    write_file(machine, &daemon, &plan.daemon, PROGRAM_MODE, root, WHEEL)?;
    let command = paths.command();
    ensure_shared_folder(command.parent().unwrap_or(&command))?;
    write_file(machine, &command, &plan.command, PROGRAM_MODE, root, WHEEL)?;
    install_settings(machine, &layout.settings_file(), service)?;

    let start_settings = paths.start_settings();
    ensure_shared_folder(start_settings.parent().unwrap_or(&start_settings))?;
    write_file(
        machine,
        &start_settings,
        START_SETTINGS,
        PUBLIC_FILE_MODE,
        root,
        WHEEL,
    )?;
    machine.start_service(&start_settings)?;

    plan.record.state = InstallState::Installed;
    write_record(machine, paths, &plan.record)
}

/// An empty settings file, or the one that is there with the owner and mode it needs.
fn install_settings(machine: &impl Machine, settings: &Path, service: u32) -> io::Result<()> {
    let root = machine.administrator();
    if settings.exists() {
        fs::set_permissions(settings, fs::Permissions::from_mode(SETTINGS_MODE))?;
        return machine.give(settings, root, service);
    }
    write_file(machine, settings, b"", SETTINGS_MODE, root, service)
}

fn wait_for_service(paths: &InstallPaths, machine: &impl Machine, service_user: u32) -> Outcome {
    let layout = paths.layout();
    let started = machine.now();
    let left = || STATUS_TIME_LIMIT.saturating_sub(machine.now().duration_since(started));
    loop {
        // Asking takes time too, so each question gets what is left of the whole.
        if let Some(status) = machine.status(&layout, service_user, left()) {
            return Outcome::Completed(format!("sig-comm is installed.\n\n{status}"));
        }
        if left().is_zero() {
            return Outcome::refused(
                "sig-comm is installed, but did not answer within 30 seconds.",
                &format!(
                    "Look at the log in {}, then run `sudo sig-comm status`.",
                    layout.logs_folder().display()
                ),
            );
        }
        machine.pause(STATUS_INTERVAL);
    }
}
