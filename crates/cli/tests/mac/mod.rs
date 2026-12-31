//! A Mac the test describes: a folder that stands for its disk, and its accounts and service.
//! The test's own user stands for root.

#![allow(dead_code, reason = "each test file uses a part of it")]

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;
use std::fs::{self, Permissions};
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use sig_comm_cli::commands::{Outcome, install, uninstall, upgrade};
use sig_comm_cli::machine::{Machine, Waiting};
use sig_comm_cli::terminal::Terminal;
use sig_comm_contract::status::ReadinessReport;
use sig_comm_contract::upgrade::ReleaseManifest;
use sig_comm_core::installation::{FoundAccount, System};
use sig_comm_core::layout::{InstallPaths, Layout};
use sig_comm_platform::private_files::effective_user_id;

pub const ANSWER: &str = "sig-comm is not ready to send or receive messages.\n- Not linked.\n  \
                          Next: run `sudo sig-comm link`.\n";

/// A program being started holds a copy of every open file for a moment, and so may still hold the
/// lock another test's command has let go of. Commands run together; a program starts alone.
static PROGRAM_STARTS: RwLock<()> = RwLock::new(());

fn at_work() -> RwLockReadGuard<'static, ()> {
    PROGRAM_STARTS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
}

/// What a program prints, started while no command of another test is at work.
pub fn output_alone(command: &mut Command) -> Output {
    let _alone = PROGRAM_STARTS
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    command.output().expect("the program runs")
}

#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a separate fact about the computer"
)]
pub struct State {
    pub system: Option<System>,
    /// Whether the command runs with administrator rights.
    pub is_root: bool,
    pub user_account: Option<u32>,
    pub group_account: Option<u32>,
    /// IDs that other users and other groups have.
    pub taken_user_ids: BTreeSet<u32>,
    pub taken_group_ids: BTreeSet<u32>,
    /// By inode, so that a file keeps its owner when it is renamed into place.
    owners: BTreeMap<u64, (u32, u32)>,
    pub is_running: bool,
    pub starts: u32,
    /// The version that runs, and whether it was started to wait.
    running: String,
    pub is_held: bool,
    /// Versions that start and never say they are ready.
    pub never_ready: BTreeSet<String>,
    /// Versions that run while held and then cannot open what apps connect to.
    pub cannot_serve: BTreeSet<String>,
    /// Why the daemon cannot work, whatever its version.
    pub blocked: Vec<String>,
    /// The version that took each message, in order. Each is also a line in the data.
    pub traffic: Vec<String>,
    pub free_bytes: u64,
    /// The privileged step at which the whole process stops, as a crash or power cut would.
    pub dies_at: Option<u32>,
    pub answers: bool,
    /// How long the daemon takes to answer a question about its state.
    pub answer_takes: Duration,
    /// How long each question about readiness was given.
    pub readiness_waits: Vec<Duration>,
    pub waiting: Option<Waiting>,
    pub paused: Duration,
    /// Privileged steps taken, and the one that is to fail, as if the run stopped there.
    pub steps: u32,
    pub fails_at: Option<u32>,
}

pub struct FakeMac {
    folder: PathBuf,
    started: Instant,
    pub state: RefCell<State>,
}

/// One thing on the disk: its path, permissions, content and owner.
pub type Entry = (PathBuf, u32, Option<Vec<u8>>, Option<(u32, u32)>);

impl Drop for FakeMac {
    fn drop(&mut self) {
        // Best effort: what is left is in the temporary folder.
        let _left_behind = fs::remove_dir_all(&self.folder);
    }
}

impl FakeMac {
    /// Apple Silicon with macOS 27, both programs ready to install, nothing installed.
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("sci{}-{number}", std::process::id()));
        fs::create_dir(&folder).expect("a folder");
        for part in [
            "source",
            "disk",
            "disk/Library",
            "disk/usr",
            "disk/usr/local",
        ] {
            fs::create_dir(folder.join(part)).expect("a folder");
            fs::set_permissions(folder.join(part), Permissions::from_mode(0o755)).expect("mode");
        }
        let mac = Self {
            folder,
            started: Instant::now(),
            state: RefCell::new(State {
                system: Some(System {
                    major: 27,
                    is_apple_silicon: true,
                }),
                is_root: true,
                user_account: None,
                group_account: None,
                taken_user_ids: BTreeSet::new(),
                taken_group_ids: BTreeSet::new(),
                owners: BTreeMap::new(),
                is_running: false,
                starts: 0,
                running: String::new(),
                is_held: false,
                never_ready: BTreeSet::new(),
                cannot_serve: BTreeSet::new(),
                blocked: Vec::new(),
                traffic: Vec::new(),
                free_bytes: u64::MAX,
                dies_at: None,
                answers: true,
                answer_takes: Duration::ZERO,
                readiness_waits: Vec::new(),
                waiting: None,
                paused: Duration::ZERO,
                steps: 0,
                fails_at: None,
            }),
        };
        mac.offer("first");
        mac
    }

    /// Puts programs of this version into the source folder.
    pub fn offer(&self, version: &str) {
        for name in ["sig-comm", "sig-commd"] {
            fs::write(self.source().join(name), format!("{name} {version}")).expect("a program");
        }
    }

    pub fn source(&self) -> PathBuf {
        self.folder.join("source")
    }

    pub fn paths(&self) -> InstallPaths {
        InstallPaths::new(self.folder.join("disk"))
    }

    pub fn on_disk(&self, path: &str) -> PathBuf {
        self.folder.join("disk").join(path)
    }

    pub fn install(&self) -> Outcome {
        let _at_work = at_work();
        install::run(&self.source(), &self.paths(), self)
    }

    pub fn upgrade(&self, (folder, sha256): &(PathBuf, String)) -> Outcome {
        let _at_work = at_work();
        upgrade::run(folder, sha256, &self.paths(), self)
    }

    pub fn recover(&self) -> Outcome {
        let _at_work = at_work();
        upgrade::recover(&self.paths(), self)
    }

    /// Uninstalls with these lines typed at the questions.
    pub fn uninstall(&self, typed: &[&str]) -> (Outcome, String) {
        let _at_work = at_work();
        let mut terminal = Typed::new(typed);
        let outcome = uninstall::run(&self.paths(), self, &mut terminal);
        (outcome, terminal.shown)
    }

    pub fn owner(&self, path: &Path) -> Option<(u32, u32)> {
        let inode = fs::symlink_metadata(path).expect("there").ino();
        self.state.borrow().owners.get(&inode).copied()
    }

    /// For a file the test has just made: a file system may hand it the number of a deleted one,
    /// whose owner this Mac still has.
    pub fn forget_owner(&self, path: &Path) {
        let inode = fs::symlink_metadata(path).expect("there").ino();
        self.state.borrow_mut().owners.remove(&inode);
    }

    /// Everything on the disk.
    pub fn tree(&self) -> Vec<Entry> {
        let mut entries = Vec::new();
        self.walk(&self.folder.join("disk"), &mut entries);
        entries.sort();
        entries
    }

    fn walk(&self, folder: &Path, entries: &mut Vec<Entry>) {
        for entry in fs::read_dir(folder).expect("readable") {
            let path = entry.expect("an entry").path();
            let metadata = fs::symlink_metadata(&path).expect("there");
            let content = metadata
                .is_file()
                .then(|| fs::read(&path).expect("readable"));
            let relative = path
                .strip_prefix(self.folder.join("disk"))
                .expect("on the disk")
                .to_owned();
            entries.push((
                relative,
                metadata.permissions().mode() & 0o7777,
                content,
                self.state.borrow().owners.get(&metadata.ino()).copied(),
            ));
            if metadata.is_dir() {
                self.walk(&path, entries);
            }
        }
    }

    fn step(&self) -> io::Result<()> {
        let mut state = self.state.borrow_mut();
        state.steps += 1;
        let (step, dies_at, fails_at) = (state.steps, state.dies_at, state.fails_at);
        drop(state);
        assert!(dies_at != Some(step), "the process stops here");
        if fails_at == Some(step) {
            return Err(io::Error::other("interrupted"));
        }
        Ok(())
    }

    fn marker(&self) -> PathBuf {
        self.paths().layout().hold_marker()
    }

    fn data_file(&self) -> PathBuf {
        self.paths().layout().data_folder().join("sig-comm.db")
    }

    /// A line in the data, as a daemon that opens or uses it would leave.
    fn note(&self, line: &str) {
        if let Ok(mut data) = fs::OpenOptions::new().append(true).open(self.data_file()) {
            writeln!(data, "{line}").expect("noted");
        }
    }

    pub fn installed_version(&self) -> String {
        let program = fs::read_to_string(self.paths().daemon()).expect("installed");
        let version = program.strip_prefix("sig-commd ").expect("a daemon");
        if version == "first" {
            sig_comm_core::VERSION.to_owned()
        } else {
            version.to_owned()
        }
    }

    /// Starts whatever daemon is installed, as launchd would.
    fn launch(&self) {
        let version = self.installed_version();
        let is_held = self.marker().exists();
        if version != sig_comm_core::VERSION {
            self.note(&format!("opened by {version}"));
        }
        let mut state = self.state.borrow_mut();
        // launchd takes the request all the same: the daemon ends as it starts.
        state.is_running = is_held || !state.cannot_serve.contains(&version);
        if !state.is_running {
            return;
        }
        state.running = version;
        state.is_held = is_held;
        drop(state);
        if !is_held {
            self.take_message();
        }
    }

    fn take_message(&self) {
        let version = self.state.borrow().running.clone();
        self.note(&format!("message to {version}"));
        self.state.borrow_mut().traffic.push(version);
    }

    /// The Mac restarts: macOS starts the service again, whatever had happened to it.
    pub fn reboot(&self) {
        self.state.borrow_mut().is_running = false;
        if self.paths().start_settings().exists() && self.paths().daemon().exists() {
            self.launch();
        }
    }

    /// A release of this version, as the release script makes it, and the checksum it prints.
    pub fn release(&self, version: &str) -> (PathBuf, String) {
        let folder = self.folder.join(format!("release-{version}"));
        fs::create_dir_all(&folder).expect("a folder");
        let (daemon, command) = (
            format!("sig-commd {version}"),
            format!("sig-comm {version}"),
        );
        fs::write(folder.join("sig-commd"), &daemon).expect("written");
        fs::write(folder.join("sig-comm"), &command).expect("written");
        let manifest = ReleaseManifest {
            version: version.to_owned(),
            data_layout: 1,
            oldest_readable_layout: 1,
            daemon_sha256: sha256(daemon.as_bytes()),
            command_sha256: sha256(command.as_bytes()),
        };
        fs::write(folder.join("release.json"), manifest.to_bytes()).expect("written");
        (folder, sha256(&manifest.to_bytes()))
    }
}

impl Machine for FakeMac {
    fn administrator(&self) -> u32 {
        effective_user_id()
    }

    fn is_administrator(&self) -> bool {
        self.state.borrow().is_root
    }

    fn system(&self) -> Option<System> {
        self.state.borrow().system
    }

    fn service_account(&self) -> io::Result<FoundAccount> {
        let state = self.state.borrow();
        Ok(FoundAccount {
            user_id: state.user_account,
            group_id: state.group_account,
        })
    }

    fn is_free_user_id(&self, id: u32) -> io::Result<bool> {
        Ok(!self.state.borrow().taken_user_ids.contains(&id))
    }

    fn is_free_group_id(&self, id: u32) -> io::Result<bool> {
        Ok(!self.state.borrow().taken_group_ids.contains(&id))
    }

    fn create_service_account(&self, id: u32) -> io::Result<()> {
        self.step()?;
        let mut state = self.state.borrow_mut();
        state.user_account = Some(id);
        state.group_account = Some(id);
        Ok(())
    }

    fn remove_service_account(&self) -> io::Result<()> {
        self.step()?;
        let mut state = self.state.borrow_mut();
        state.user_account = None;
        state.group_account = None;
        Ok(())
    }

    fn give(&self, path: &Path, user: u32, group: u32) -> io::Result<()> {
        self.step()?;
        let inode = fs::symlink_metadata(path)?.ino();
        self.state.borrow_mut().owners.insert(inode, (user, group));
        Ok(())
    }

    fn start_service(&self, start_settings: &Path) -> io::Result<()> {
        self.step()?;
        assert!(start_settings.is_file(), "started without its settings");
        self.state.borrow_mut().starts += 1;
        self.launch();
        Ok(())
    }

    fn stop_service(&self) -> io::Result<()> {
        self.step()?;
        self.state.borrow_mut().is_running = false;
        Ok(())
    }

    fn status(&self, _layout: &Layout, _service_user: u32, within: Duration) -> Option<String> {
        let mut state = self.state.borrow_mut();
        // As a read time limit does: the question ends when its time is up.
        let takes = state.answer_takes.min(within);
        state.paused += takes;
        let is_in_time = takes == state.answer_takes && !within.is_zero();
        (is_in_time && state.is_running && state.answers).then(|| ANSWER.to_owned())
    }

    fn waiting(&self, _layout: &Layout, _service_user: u32) -> Option<Waiting> {
        self.state.borrow().waiting
    }

    fn pause(&self, length: Duration) {
        self.state.borrow_mut().paused += length;
    }

    fn now(&self) -> Instant {
        self.started + self.state.borrow().paused
    }

    fn free_bytes(&self, _folder: &Path) -> io::Result<u64> {
        Ok(self.state.borrow().free_bytes)
    }

    /// Answers even when that took longer than asked, which the caller has to see for itself.
    fn readiness(
        &self,
        _layout: &Layout,
        _service_user: u32,
        within: Duration,
    ) -> Option<ReadinessReport> {
        let mut state = self.state.borrow_mut();
        let takes = state.answer_takes;
        state.paused += takes;
        state.readiness_waits.push(within);
        if !state.is_running || state.never_ready.contains(&state.running) {
            return None;
        }
        let mut blocked = state.blocked.clone();
        if state.is_held {
            blocked.push("upgrade_held".to_owned());
        }
        Some(ReadinessReport {
            version: state.running.clone(),
            blocked,
        })
    }

    fn enable_traffic(&self, _layout: &Layout, _service_user: u32) -> io::Result<()> {
        self.step()?;
        let is_refused = {
            let state = self.state.borrow();
            !state.is_running || state.cannot_serve.contains(&state.running)
        };
        if self.marker().exists() || is_refused {
            return Err(io::Error::other("refused"));
        }
        if self.state.borrow().is_held {
            self.state.borrow_mut().is_held = false;
            self.take_message();
        }
        Ok(())
    }
}

pub fn sha256(content: &[u8]) -> String {
    Sha256::digest(content)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").expect("written");
            hex
        })
}

/// A terminal with someone at it who types these lines.
pub struct Typed {
    lines: VecDeque<String>,
    pub shown: String,
    pub is_interactive: bool,
}

impl Typed {
    pub fn new(lines: &[&str]) -> Self {
        Self {
            lines: lines.iter().map(|line| format!("{line}\n")).collect(),
            shown: String::new(),
            is_interactive: true,
        }
    }
}

impl Terminal for Typed {
    fn is_interactive(&self) -> bool {
        self.is_interactive
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.shown.push_str(text);
        Ok(())
    }

    fn read_line(&mut self) -> Option<String> {
        self.lines.pop_front()
    }
}

pub fn completed(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Completed(text) => text,
        other => panic!("not completed: {other:?}"),
    }
}

pub fn refusal(outcome: &Outcome) -> &str {
    match outcome {
        Outcome::Refused(text) => text,
        other => panic!("not refused: {other:?}"),
    }
}
