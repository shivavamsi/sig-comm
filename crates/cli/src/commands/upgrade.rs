//! Replaces the installed version with a newer one, or leaves the installed one as it was. Each
//! stage is written down before the step it names, so that a failure, or a restart at any moment,
//! ends with one version and the data that belongs to it.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sig_comm_contract::installation::InstallationRecord;
use sig_comm_contract::upgrade::{ReleaseManifest, UpgradeRecord};
use sig_comm_core::installation::{InstallState, System};
use sig_comm_core::layout::InstallPaths;
use sig_comm_core::safe_text::printable;
use sig_comm_core::upgrade::{
    DATA_LAYOUTS, HELD, Layouts, Recovery, Stage, check_upgrade, is_ready_after,
};

use crate::commands::Outcome;
use crate::machine::Machine;
use crate::service_files::{
    COMMAND_PROGRAM, DAEMON_PROGRAM, PRIVATE_FILE_MODE, PRIVATE_FOLDER_MODE, PROGRAM_MODE,
    PUBLIC_FILE_MODE, SETTINGS_MODE, WHEEL, ensure_folder, hand_over, lock, ordinary_file,
    read_record, read_upgrade, remove_file, remove_folder, sha256_hex, unsafe_destination,
    write_file, write_record,
};

const MANIFEST: &str = "release.json";
const RECOVERY_SETTINGS: &[u8] = include_bytes!("../../../../packaging/com.sig-comm.upgrade.plist");
const READINESS_TIME_LIMIT: Duration = Duration::from_secs(60);
const READINESS_INTERVAL: Duration = Duration::from_millis(500);
const RECOVER: &str = "Run `sudo sig-comm upgrade --recover`.";
const NOTHING_CHANGED: &str = "Nothing was changed.";
/// The programs that wait in the upgrade folder. The old command runs from there after a restart.
const KEPT_PROGRAM_MODE: u32 = 0o700;

/// Why an upgrade does not start, and what to do about it.
struct Why {
    reason: String,
    next_step: &'static str,
}

impl Why {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            next_step: NOTHING_CHANGED,
        }
    }

    fn then(mut self, next_step: &'static str) -> Self {
        self.next_step = next_step;
        self
    }
}

impl From<io::Error> for Why {
    fn from(error: io::Error) -> Self {
        Self::new(format!("{error}."))
    }
}

struct Programs {
    daemon: Vec<u8>,
    command: Vec<u8>,
}

/// A release that is what its checksum says.
struct Offer {
    manifest: ReleaseManifest,
    programs: Programs,
}

/// What is to be done, found out before anything is changed.
struct Plan {
    record: UpgradeRecord,
    service_user: u32,
    new: Programs,
    old: Programs,
}

/// How an upgrade that was written down came to rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Upgraded,
    /// The service never stopped.
    Refused,
    /// The previous version is back.
    Returned,
}

/// The one outcome, the versions it is about, and what more there is to say.
fn told(word: &str, old: &str, new: &str, why: Option<&str>, next_step: Option<&str>) -> String {
    let mut text = format!("{word}: {} -> {}\n", printable(old), printable(new));
    if let Some(why) = why {
        text = format!("{text}Why: {}\n", printable(why));
    }
    if let Some(next_step) = next_step {
        text = format!("{text}Next: {}\n", printable(next_step));
    }
    text
}

fn refused(old: &str, new: &str, why: &Why) -> Outcome {
    Outcome::Refused(told(
        "refused",
        old,
        new,
        Some(&why.reason),
        Some(why.next_step),
    ))
}

pub fn run(source: &Path, checksum: &str, paths: &InstallPaths, machine: &impl Machine) -> Outcome {
    let unknown = "unknown";
    let (_lock, installed) = match hold(paths, machine) {
        Ok(held) => held,
        Err(why) => return refused(unknown, unknown, &why),
    };
    let old = installed.version.clone();
    let offer = match offered(source, checksum) {
        Ok(offer) => offer,
        Err(why) => return refused(&old, unknown, &why),
    };
    let new = offer.manifest.version.clone();
    let mut plan = match plan(offer, installed, paths, machine) {
        Ok(plan) => plan,
        Err(why) => return refused(&old, &new, &why),
    };
    let service_user = plan.service_user;
    // Left by a run that ended before it could clear them. Gone before anything is written down,
    // so that a failure is never answered from an earlier upgrade's record.
    if let Err(error) = discard(paths) {
        return refused(&old, &new, &error.into());
    }
    let Err(error) = advance(&mut plan, paths, machine) else {
        return Outcome::Completed(told("upgraded", &old, &new, None, None));
    };
    let why = format!("{error}.");
    match settle(paths, machine, service_user) {
        Ok(Ending::Upgraded) => Outcome::Completed(told("upgraded", &old, &new, None, None)),
        Ok(Ending::Refused) => refused(&old, &new, &Why::new(why).then(NOTHING_CHANGED)),
        Ok(Ending::Returned) => Outcome::Refused(told(
            "returned",
            &old,
            &new,
            Some(&why),
            Some("The previous version is running again, with its data as it was."),
        )),
        Err(also) => Outcome::Refused(told(
            "unfinished",
            &old,
            &new,
            Some(&format!("{why} Then: {also}.")),
            Some(RECOVER),
        )),
    }
}

/// Finishes or undoes an upgrade that was interrupted.
pub fn recover(paths: &InstallPaths, machine: &impl Machine) -> Outcome {
    let (_lock, installed) = match hold(paths, machine) {
        Ok(held) => held,
        Err(why) => return Outcome::refused(&why.reason, why.next_step),
    };
    let unfinished = |error: io::Error| Outcome::refused(&format!("{error}."), RECOVER);
    let record = match read_upgrade(paths) {
        Ok(Some(record)) => record,
        Ok(None) => {
            return clear_stray_hold(paths, machine, installed.service_user_id)
                .unwrap_or_else(unfinished);
        }
        Err(error) => return unfinished(error),
    };
    match settle(paths, machine, installed.service_user_id) {
        Ok(ending) => {
            let word = match ending {
                Ending::Upgraded => "upgraded",
                Ending::Refused => "refused",
                Ending::Returned => "returned",
            };
            let (old, new) = (&record.old_version, &record.new_version);
            Outcome::Completed(told(word, old, new, None, None))
        }
        Err(error) => unfinished(error),
    }
}

/// Writes the release.json of the two programs in `folder`, which were built along with this one.
#[must_use]
pub fn describe_release(folder: &Path) -> Outcome {
    let (Some(daemon), Some(command)) = (
        ordinary_file(&folder.join(DAEMON_PROGRAM)),
        ordinary_file(&folder.join(COMMAND_PROGRAM)),
    ) else {
        return Outcome::refused("both programs have to be in the folder.", NOTHING_CHANGED);
    };
    let manifest = ReleaseManifest {
        version: sig_comm_core::VERSION.to_owned(),
        data_layout: DATA_LAYOUTS.writes,
        oldest_readable_layout: DATA_LAYOUTS.reads_from,
        daemon_sha256: sha256_hex(&daemon),
        command_sha256: sha256_hex(&command),
    }
    .to_bytes();
    match fs::write(folder.join(MANIFEST), &manifest) {
        Ok(()) => Outcome::Completed(format!("{}\n", sha256_hex(&manifest))),
        Err(error) => Outcome::refused(&format!("{error}."), NOTHING_CHANGED),
    }
}

/// The installation, held against a second upgrade or recovery until the file is dropped.
fn hold(paths: &InstallPaths, machine: &impl Machine) -> Result<(File, InstallationRecord), Why> {
    if !machine.is_administrator() {
        return Err(
            Why::new("upgrading needs administrator rights.").then("Run it again with sudo.")
        );
    }
    let installed = || {
        read_record(paths)?
            .filter(|record| record.state != InstallState::Removed)
            .ok_or_else(|| Why::new("sig-comm is not installed."))
    };
    // Looked at first, so that no lock file is made where nothing is installed.
    installed()?;
    let held = lock(paths)?;
    // Read again, because the run that held the lock before may have changed it.
    Ok((held, installed()?))
}

fn offered(source: &Path, checksum: &str) -> Result<Offer, Why> {
    let file = |name: &str| {
        ordinary_file(&source.join(name))
            .ok_or_else(|| Why::new(format!("{name} is not here as an ordinary file.")))
    };
    let manifest = file(MANIFEST)?;
    if !sha256_hex(&manifest).eq_ignore_ascii_case(checksum) {
        return Err(Why::new(
            "release.json does not have the checksum given with --sha256.",
        ));
    }
    let manifest = ReleaseManifest::parse(&manifest)
        .map_err(|_malformed| Why::new("release.json cannot be read."))?;
    let checked = |name: &str, sha256: &str| {
        let content = file(name)?;
        if sha256_hex(&content) == sha256 {
            Ok(content)
        } else {
            Err(Why::new(format!("{name} does not match release.json.")))
        }
    };
    let programs = Programs {
        daemon: checked(DAEMON_PROGRAM, &manifest.daemon_sha256)?,
        command: checked(COMMAND_PROGRAM, &manifest.command_sha256)?,
    };
    Ok(Offer { manifest, programs })
}

/// Looks at everything that could make the upgrade, or the way back, fail. Nothing is changed.
fn plan(
    offer: Offer,
    installed: InstallationRecord,
    paths: &InstallPaths,
    machine: &impl Machine,
) -> Result<Plan, Why> {
    let Offer { manifest, programs } = offer;
    if installed.state != InstallState::Installed {
        return Err(Why::new("an installation or removal is unfinished.")
            .then("Finish it first, with `sudo sig-comm install` or `uninstall`."));
    }
    // The command that writes an upgrade down is the one that reads it again after a restart.
    if installed.version != sig_comm_core::VERSION {
        return Err(Why::new(format!(
            "this is not the installed command, which is version {}.",
            installed.version
        ))
        .then("Run `sudo /usr/local/bin/sig-comm upgrade`."));
    }
    if !machine.system().is_some_and(System::is_supported) {
        return Err(Why::new(
            "sig-comm runs as a service only on macOS 27.0 or newer on Apple Silicon.",
        ));
    }
    if let Some(path) = unsafe_destination(paths, machine.administrator()) {
        return Err(Why::new(format!(
            "{} is a link, is of the wrong kind or can be changed by another user.",
            path.display()
        )));
    }
    if read_upgrade(paths)?.is_some_and(|record| {
        record.stage != Stage::Finished && record.stage.recovery() != Recovery::Discard
    }) {
        return Err(Why::new("an earlier upgrade is unfinished.").then(RECOVER));
    }
    let offered_layouts = Layouts {
        writes: manifest.data_layout,
        reads_from: manifest.oldest_readable_layout,
    };
    check_upgrade(
        &installed.version,
        &manifest.version,
        installed.data_layout,
        offered_layouts,
    )
    .map_err(|why| Why::new(why.to_string()))?;

    let old = Programs {
        daemon: installed_program(&paths.daemon(), &installed.daemon_sha256)?,
        command: installed_program(&paths.command(), &installed.command_sha256)?,
    };
    check_room(&programs, &old, paths, machine)?;
    let blocked_before = machine
        .readiness(
            &paths.layout(),
            installed.service_user_id,
            READINESS_TIME_LIMIT,
        )
        .map(|report| report.blocked);
    Ok(Plan {
        record: UpgradeRecord {
            stage: Stage::Prepared,
            old_version: installed.version,
            new_version: manifest.version,
            data_layout: manifest.data_layout,
            daemon_sha256: manifest.daemon_sha256,
            command_sha256: manifest.command_sha256,
            blocked_before,
            copy_sha256: None,
        },
        service_user: installed.service_user_id,
        new: programs,
        old,
    })
}

/// The program to return to has to be the one that was installed.
fn installed_program(path: &Path, sha256: &str) -> Result<Vec<u8>, Why> {
    ordinary_file(path)
        .filter(|content| sha256_hex(content) == sha256)
        .ok_or_else(|| {
            Why::new(format!(
                "{} is not the one that was installed.",
                path.display()
            ))
            .then("Nothing was changed. Restore the installed program first.")
        })
}

/// Room for a copy of the data and settings, of the old programs, and of the new ones twice:
/// staged, and beside the old one while it is replaced.
fn check_room(
    new: &Programs,
    old: &Programs,
    paths: &InstallPaths,
    machine: &impl Machine,
) -> Result<(), Why> {
    let layout = paths.layout();
    let length = |content: &[u8]| u64::try_from(content.len()).unwrap_or(u64::MAX);
    let settings = fs::metadata(layout.settings_file()).map_or(0, |found| found.len());
    let needed = [
        size_of(&layout.data_folder())?,
        settings,
        length(&new.daemon).saturating_mul(2),
        length(&new.command).saturating_mul(2),
        length(&old.daemon),
        length(&old.command),
    ]
    .into_iter()
    .fold(0, u64::saturating_add);
    let free = machine.free_bytes(&paths.base_folder())?;
    if free < needed {
        return Err(Why::new(format!(
            "upgrading needs {needed} bytes free, and there are {free}."
        )));
    }
    Ok(())
}

fn size_of(folder: &Path) -> io::Result<u64> {
    let mut bytes: u64 = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let found = fs::symlink_metadata(entry.path())?;
        let size = if found.is_dir() {
            size_of(&entry.path())?
        } else {
            found.len()
        };
        bytes = bytes.saturating_add(size);
    }
    Ok(bytes)
}

fn save(
    record: &mut UpgradeRecord,
    stage: Stage,
    paths: &InstallPaths,
    machine: &impl Machine,
) -> io::Result<()> {
    record.stage = stage;
    write_file(
        machine,
        &paths.upgrade_folder().join("record.json"),
        &record.to_bytes(),
        PRIVATE_FILE_MODE,
        machine.administrator(),
        WHEEL,
    )
}

fn advance(plan: &mut Plan, paths: &InstallPaths, machine: &impl Machine) -> io::Result<()> {
    let root = machine.administrator();
    let kept = paths.upgrade_folder();
    let start_settings = paths.start_settings();

    ensure_folder(machine, &kept, PRIVATE_FOLDER_MODE, root, WHEEL)?;
    for (folder, programs) in [("new", &plan.new), ("old", &plan.old)] {
        let folder = kept.join(folder);
        ensure_folder(machine, &folder, PRIVATE_FOLDER_MODE, root, WHEEL)?;
        for (name, content) in [
            (DAEMON_PROGRAM, &programs.daemon),
            (COMMAND_PROGRAM, &programs.command),
        ] {
            let path = folder.join(name);
            write_file(machine, &path, content, KEPT_PROGRAM_MODE, root, WHEEL)?;
        }
    }
    save(&mut plan.record, Stage::Prepared, paths, machine)?;

    write_file(
        machine,
        &paths.recovery_settings(),
        RECOVERY_SETTINGS,
        PUBLIC_FILE_MODE,
        root,
        WHEEL,
    )?;
    save(&mut plan.record, Stage::Stopped, paths, machine)?;
    let marker = paths.layout().hold_marker();
    write_file(machine, &marker, b"", PUBLIC_FILE_MODE, root, WHEEL)?;
    machine.stop_service()?;
    plan.record.copy_sha256 = Some(copy_data(paths, machine)?);

    save(&mut plan.record, Stage::Installed, paths, machine)?;
    let offered = [&*plan.record.daemon_sha256, &*plan.record.command_sha256];
    install_programs(&kept.join("new"), offered, paths, machine)?;

    save(&mut plan.record, Stage::Held, paths, machine)?;
    machine.start_service(&start_settings)?;
    let record = &plan.record;
    await_answer(
        &record.new_version,
        plan.service_user,
        paths,
        machine,
        |blocked| is_ready_after(record.blocked_before.as_deref(), blocked),
    )?;

    save(&mut plan.record, Stage::TrafficAllowed, paths, machine)?;
    forward(&mut plan.record, plan.service_user, paths, machine)?;
    // The upgrade is done. What cannot be cleared now goes with the next upgrade or restart.
    let _left_behind = discard(paths);
    Ok(())
}

/// Copies the data and settings of the stopped service. The copy is there whole or not at all.
/// Returns the checksum to hold it against before it is used.
fn copy_data(paths: &InstallPaths, machine: &impl Machine) -> io::Result<String> {
    let kept = paths.upgrade_folder();
    let partial = kept.join("data.partial");
    let data = paths.layout().data_folder();
    let settings = paths.layout().settings_file();
    let checksum = data_sha256(&data, &settings)?;
    copy_folder(&data, &partial, machine)?;
    if settings.exists() {
        write_file(
            machine,
            &kept.join("settings.toml"),
            &fs::read(settings)?,
            PRIVATE_FILE_MODE,
            machine.administrator(),
            WHEEL,
        )?;
    }
    fs::rename(partial, kept.join("data"))?;
    File::open(kept)?.sync_all()?;
    Ok(checksum)
}

/// One checksum for a data folder and a settings file: which files there are and what is in them.
fn data_sha256(data: &Path, settings: &Path) -> io::Result<String> {
    let mut listing = Vec::new();
    list_checksums(data, data, &mut listing)?;
    listing.sort_unstable();
    match fs::read(settings) {
        Ok(content) => listing.push(format!("settings {}", sha256_hex(&content))),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(sha256_hex(listing.join("\n").as_bytes()))
}

/// Links are left out, as the copy leaves them.
fn list_checksums(base: &Path, folder: &Path, listing: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        let found = fs::symlink_metadata(&path)?;
        if found.is_dir() {
            list_checksums(base, &path, listing)?;
            continue;
        }
        if found.is_file() {
            let name = path.strip_prefix(base).unwrap_or(&path);
            // The name is hashed too, so that no name can pass for two entries.
            let name = sha256_hex(name.as_os_str().as_encoded_bytes());
            listing.push(format!("{name} {}", sha256_hex(&fs::read(&path)?)));
        }
    }
    Ok(())
}

/// Copies what is in a folder into a new one of root's. Links are left behind.
fn copy_folder(from: &Path, to: &Path, machine: &impl Machine) -> io::Result<()> {
    let root = machine.administrator();
    ensure_folder(machine, to, PRIVATE_FOLDER_MODE, root, WHEEL)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let found = fs::symlink_metadata(&path)?;
        if found.is_dir() {
            copy_folder(&path, &target, machine)?;
            continue;
        }
        // A file that cannot be read stops the upgrade: a copy with a gap is no way back.
        if found.is_file() {
            let content = fs::read(&path)?;
            write_file(machine, &target, &content, PRIVATE_FILE_MODE, root, WHEEL)?;
        }
    }
    File::open(to)?.sync_all()
}

/// Installs the daemon and the command kept in `from`, each only if it is still the program of
/// that checksum.
fn install_programs(
    from: &Path,
    [daemon_sha256, command_sha256]: [&str; 2],
    paths: &InstallPaths,
    machine: &impl Machine,
) -> io::Result<()> {
    let root = machine.administrator();
    for (name, sha256, to) in [
        (DAEMON_PROGRAM, daemon_sha256, paths.daemon()),
        (COMMAND_PROGRAM, command_sha256, paths.command()),
    ] {
        let content = fs::read(from.join(name))?;
        if sha256_hex(&content) != sha256 {
            return Err(io::Error::other(format!(
                "the kept copy of {name} is damaged"
            )));
        }
        write_file(machine, &to, &content, PROGRAM_MODE, root, WHEEL)?;
    }
    Ok(())
}

/// Waits up to a minute for the version to answer, with reasons for being blocked that
/// `is_wanted` accepts.
fn await_answer(
    version: &str,
    service_user: u32,
    paths: &InstallPaths,
    machine: &impl Machine,
    is_wanted: impl Fn(&[String]) -> bool,
) -> io::Result<()> {
    let layout = paths.layout();
    let started = machine.now();
    let left = || READINESS_TIME_LIMIT.saturating_sub(machine.now().duration_since(started));
    while !left().is_zero() {
        let is_ready = machine
            .readiness(&layout, service_user, left())
            .is_some_and(|report| report.version == version && is_wanted(&report.blocked));
        // An answer that came after the minute counts for nothing, whatever it says.
        if is_ready && machine.now().duration_since(started) <= READINESS_TIME_LIMIT {
            return Ok(());
        }
        machine.pause(READINESS_INTERVAL);
    }
    Err(io::Error::other(
        "the service did not become ready within 60 seconds",
    ))
}

/// Lets the new version take traffic. From the first line on there is no way back.
fn forward(
    record: &mut UpgradeRecord,
    service_user: u32,
    paths: &InstallPaths,
    machine: &impl Machine,
) -> io::Result<()> {
    // Written again so that it is surely on the disk before anything of the old version goes.
    save(record, Stage::TrafficAllowed, paths, machine)?;
    remove_folder(&paths.upgrade_folder().join("data"))?;
    remove_file(&paths.upgrade_folder().join("settings.toml"))?;
    remove_file(&paths.layout().hold_marker())?;
    if machine
        .enable_traffic(&paths.layout(), service_user)
        .is_err()
    {
        // Started again without the marker, it takes traffic by itself. It opens what apps connect
        // to before it answers, and ends if it cannot: an answer shows that it serves.
        machine.start_service(&paths.start_settings())?;
        await_answer(
            &record.new_version,
            service_user,
            paths,
            machine,
            |blocked| !blocked.iter().any(|reason| reason == HELD),
        )?;
    }
    let mut installed =
        read_record(paths)?.ok_or_else(|| io::Error::other("the installation record is gone"))?;
    installed.version.clone_from(&record.new_version);
    installed.data_layout = record.data_layout;
    installed.daemon_sha256.clone_from(&record.daemon_sha256);
    installed.command_sha256.clone_from(&record.command_sha256);
    write_record(machine, paths, &installed)?;
    save(record, Stage::Finished, paths, machine)
}

/// Puts the old programs, data and settings back. It may be done any number of times.
fn restore(
    record: &UpgradeRecord,
    service_user: u32,
    paths: &InstallPaths,
    machine: &impl Machine,
) -> io::Result<()> {
    let root = machine.administrator();
    let kept = paths.upgrade_folder();
    let data_copy = kept.join("data");
    machine.stop_service()?;
    // Looked at before anything goes: without a whole copy, the data that is there has to stay.
    if !data_copy.is_dir() {
        return Err(io::Error::other("the copy of the data is missing"));
    }
    let found = data_sha256(&data_copy, &kept.join("settings.toml"))?;
    if record.copy_sha256.as_ref() != Some(&found) {
        return Err(io::Error::other("the copy of the data is damaged"));
    }
    // The installation record still names the old programs: it changes only once traffic may flow.
    let old =
        read_record(paths)?.ok_or_else(|| io::Error::other("the installation record is gone"))?;
    let installed = [&*old.daemon_sha256, &*old.command_sha256];
    install_programs(&kept.join("old"), installed, paths, machine)?;
    let data = paths.layout().data_folder();
    remove_folder(&data)?;
    copy_folder(&data_copy, &data, machine)?;
    hand_over(machine, &data, service_user, service_user)?;
    match fs::read(kept.join("settings.toml")) {
        Ok(settings) => write_file(
            machine,
            &paths.layout().settings_file(),
            &settings,
            SETTINGS_MODE,
            root,
            service_user,
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn start_old(paths: &InstallPaths, machine: &impl Machine, service_user: u32) -> io::Result<()> {
    remove_file(&paths.layout().hold_marker())?;
    machine.start_service(&paths.start_settings())?;
    let installed =
        read_record(paths)?.ok_or_else(|| io::Error::other("the installation record is gone"))?;
    await_answer(
        &installed.version,
        service_user,
        paths,
        machine,
        |blocked| !blocked.iter().any(|reason| reason == HELD),
    )
}

/// Brings what is written down to rest.
fn settle(paths: &InstallPaths, machine: &impl Machine, service_user: u32) -> io::Result<Ending> {
    let Some(mut record) = read_upgrade(paths)? else {
        discard(paths)?;
        return Ok(Ending::Refused);
    };
    let ending = match record.stage.recovery() {
        Recovery::Discard => Ending::Refused,
        Recovery::StartOld | Recovery::Resume => {
            start_old(paths, machine, service_user)?;
            Ending::Returned
        }
        Recovery::Restore => {
            restore(&record, service_user, paths, machine)?;
            // Saved before the old version may take traffic, after which nothing is restored.
            save(&mut record, Stage::Returned, paths, machine)?;
            start_old(paths, machine, service_user)?;
            Ending::Returned
        }
        Recovery::Forward => {
            if record.stage != Stage::Finished {
                forward(&mut record, service_user, paths, machine)?;
            }
            Ending::Upgraded
        }
    };
    discard(paths)?;
    Ok(ending)
}

/// Clears away what an upgrade kept. The record goes with its folder.
fn discard(paths: &InstallPaths) -> io::Result<()> {
    remove_file(&paths.recovery_settings())?;
    remove_folder(&paths.upgrade_folder())
}

/// A marker without a written upgrade would keep the daemon waiting for ever.
fn clear_stray_hold(
    paths: &InstallPaths,
    machine: &impl Machine,
    service_user: u32,
) -> io::Result<Outcome> {
    discard(paths)?;
    let marker: PathBuf = paths.layout().hold_marker();
    if marker.exists() {
        start_old(paths, machine, service_user)?;
    }
    Ok(Outcome::Completed(
        "Nothing to recover: no upgrade is unfinished.\n".to_owned(),
    ))
}
