#![allow(dead_code, reason = "each test target uses part of this module")]
#![allow(clippy::panic, reason = "a test fails by panicking")]

pub mod apps;
pub mod connection;
pub mod gateway;
pub mod groups;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::fd::BorrowedFd;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, SystemTime};

use sig_comm_contract::client::{ClientError, ControlClient};
use sig_comm_contract::control::{Answer, Confirmation, Request};
use sig_comm_contract::reload::{Removal, Withdrawal};
use sig_comm_contract::status::StatusReport;
use sig_comm_core::account::{Credentials, DeviceId, NewLink, ProtocolRecord, RecordKind};
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_core::health::{DiskEncryption, Warnings};
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault, ROOT_USER};
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::{Collection, DEFAULT_DATA_BUDGET_BYTES, MAXIMUM_STORED_VALUE_BYTES};
use sig_comm_core::link::AccountId;
use sig_comm_daemon::app_socket::AppLimits;
use sig_comm_daemon::serve::{Surroundings, serve_within};
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_platform::private_files::effective_user_id;
use sig_comm_signal::simulation::{SimulatedSignal, our_identity_keys};
use sig_comm_store::{Purpose, Store, StoreError};
use tokio::sync::oneshot;

/// Settings under which one app has the chat with Alex. A text from a chat that no app has is
/// discarded.
pub const APP_WITH_ALEX: &str = "[apps.terminal]\nuser_id = 502\nchats = [\"alex\"]\n";

/// The same app with one more chat, whose contact must be trusted before settings name it.
#[must_use]
pub fn app_with_alex_and(chat: &str) -> String {
    APP_WITH_ALEX.replace(r#""alex""#, &format!(r#""alex", "{chat}""#))
}

/// Reported when a settings read has begun that will never return.
pub const STUCK: &str = "stuck";

/// A computer whose answers the test chooses.
pub struct FakeHost {
    pub caller: Mutex<Caller>,
    pub account: Mutex<Account>,
    pub disk_encryption: Mutex<DiskEncryption>,
    pub settings_fault: Mutex<Option<ProtectionFault>>,
    pub has_network: Mutex<bool>,
    /// Makes the next settings read never return, as a stuck disk would.
    pub is_stuck: Mutex<bool>,
    /// Accounts whose name or identity differs from the usual, none standing for a removed one.
    pub account_names: Mutex<HashMap<u32, Option<String>>>,
    pub identities: Mutex<HashMap<u32, Option<AccountIdentity>>>,
    pub administrators: Mutex<Vec<u32>>,
    /// How long it takes to tell what kind of account a user ID is.
    pub account_delay: Mutex<Duration>,
    pub account_checks: AtomicU32,
    /// Who was last let into the run folder.
    pub let_in: Mutex<Vec<String>>,
}

impl FakeHost {
    fn is_removed(&self, user_id: u32) -> bool {
        let changed = self.account_names.lock().expect("unpoisoned");
        changed.get(&user_id) == Some(&None)
    }
}

impl Default for FakeHost {
    fn default() -> Self {
        Self {
            caller: Mutex::new(Caller::User(ROOT_USER)),
            account: Mutex::new(Account::Ordinary),
            disk_encryption: Mutex::new(DiskEncryption::On),
            settings_fault: Mutex::new(None),
            has_network: Mutex::new(true),
            is_stuck: Mutex::new(false),
            account_names: Mutex::default(),
            identities: Mutex::default(),
            administrators: Mutex::default(),
            account_delay: Mutex::default(),
            account_checks: AtomicU32::new(0),
            let_in: Mutex::default(),
        }
    }
}

fn get<T: Copy>(value: &Mutex<T>) -> T {
    *value.lock().expect("unpoisoned")
}

/// Leaves no room for new work within a budget of 7 MB.
pub fn fill_new_work(store: &mut Store) {
    store.set_budget(7_000_000).expect("a smaller budget");
    let mut key = 0_u32;
    for size in [MAXIMUM_STORED_VALUE_BYTES, 1_000] {
        let value = vec![7; size];
        loop {
            // Above every link's keys, so that no link clears what fills the storage.
            let filler = [&[0xff][..], &key.to_be_bytes()].concat();
            let written = store.write(Purpose::NewWork, |transaction| {
                transaction.put_record(Collection::ClientIds, &filler, &value)
            });
            if written == Err(StoreError::Full) {
                break;
            }
            written.expect("saved");
            key += 1;
        }
    }
}

/// This test program again, running only the test `name`.
pub fn run_again(name: &str) -> std::process::Command {
    let mut command =
        std::process::Command::new(std::env::current_exe().expect("the test program"));
    command.args([name, "--exact", "--nocapture", "--test-threads=1"]);
    command
}

/// Sends a line to the parent test, apart from the test harness's own output.
pub fn report(line: &str) {
    std::io::stdout()
        .write_all(format!("\n{line}\n").as_bytes())
        .expect("reported");
}

pub fn set<T>(value: &Mutex<T>, new: T) {
    *value.lock().expect("unpoisoned") = new;
}

impl HostSystem for FakeHost {
    fn disk_encryption(&self) -> DiskEncryption {
        get(&self.disk_encryption)
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        get(&self.caller)
    }

    fn account(&self, user_id: u32) -> Account {
        self.account_checks.fetch_add(1, Ordering::SeqCst);
        thread::sleep(get(&self.account_delay));
        if self.is_removed(user_id) {
            return Account::Missing;
        }
        let administrators = self.administrators.lock().expect("unpoisoned");
        if administrators.contains(&user_id) {
            return Account::Administrator;
        }
        get(&self.account)
    }

    fn account_name(&self, user_id: u32) -> Option<String> {
        let changed = self.account_names.lock().expect("unpoisoned");
        changed
            .get(&user_id)
            .cloned()
            .unwrap_or_else(|| Some(format!("user{user_id}")))
    }

    fn account_identity(&self, user_id: u32) -> Option<AccountIdentity> {
        if self.is_removed(user_id) {
            return None;
        }
        let changed = self.identities.lock().expect("unpoisoned");
        changed.get(&user_id).copied().unwrap_or_else(|| {
            let mut bytes = [0x1d; 16];
            bytes[..4].copy_from_slice(&user_id.to_be_bytes());
            Some(AccountIdentity::from_bytes(bytes))
        })
    }

    fn admit_to_folder(&self, _folder: &Path, account_names: &[String]) -> bool {
        *self.let_in.lock().expect("unpoisoned") = account_names.to_vec();
        true
    }

    fn open_protected_file(&self, path: &Path) -> Result<File, ProtectionFault> {
        if get(&self.is_stuck) {
            report(STUCK);
            loop {
                thread::sleep(std::time::Duration::from_hours(1));
            }
        }
        if let Some(fault) = get(&self.settings_fault) {
            return Err(fault);
        }
        File::open(path).map_err(|_cause| ProtectionFault::Missing)
    }

    fn has_usable_network(&self) -> bool {
        get(&self.has_network)
    }
}

/// The client's view of the computer: the daemon runs as the test's own user.
pub struct ClientHost;

impl HostSystem for ClientHost {
    fn disk_encryption(&self) -> DiskEncryption {
        DiskEncryption::Unknown
    }

    fn caller(&self, _connection: BorrowedFd<'_>) -> Caller {
        Caller::User(effective_user_id())
    }

    fn account(&self, _user_id: u32) -> Account {
        Account::Unknown
    }

    fn open_protected_file(&self, _path: &Path) -> Result<File, ProtectionFault> {
        Err(ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        true
    }
}

pub const FIRST_ACCOUNT: AccountId = AccountId::from_bytes([0xa1; 16]);

pub fn linked_to(account: AccountId) -> NewLink {
    NewLink {
        credentials: Credentials {
            account,
            device: DeviceId::new(2).expect("a device"),
            password: format!("seeded for {account}"),
        },
        phone_identity: account,
        records: [
            (RecordKind::AccountIdentity, our_identity_keys()),
            (RecordKind::PhoneIdentity, our_identity_keys()),
            (
                RecordKind::AccountRegistrationId,
                1_u32.to_be_bytes().to_vec(),
            ),
            (
                RecordKind::PhoneRegistrationId,
                2_u32.to_be_bytes().to_vec(),
            ),
        ]
        .map(|(kind, content)| ProtocolRecord {
            kind,
            id: 0,
            content,
        })
        .to_vec(),
    }
}

/// A base folder with short paths, because a socket's path has little room.
pub struct Base(PathBuf);

impl Base {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("sc{}-{number}", std::process::id()));
        fs::create_dir(&path).expect("a base folder");
        Self(path)
    }

    /// Another process's base folder, which that process removes.
    pub fn existing(path: PathBuf) -> std::mem::ManuallyDrop<Self> {
        std::mem::ManuallyDrop::new(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn layout(&self) -> Layout {
        Layout::new(&self.0)
    }

    /// The daemon's data, which only one owner at a time may hold.
    pub fn store(&self) -> Store {
        let folder = self.layout().data_folder();
        fs::create_dir_all(&folder).expect("a data folder");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("mode");
        Store::open(&folder, DEFAULT_DATA_BUDGET_BYTES).expect("opens")
    }

    /// Leaves data behind as a completed link would.
    pub fn link(&self) {
        self.link_at(SystemTime::now());
    }

    pub fn link_at(&self, time: SystemTime) {
        self.store()
            .activate(&linked_to(FIRST_ACCOUNT), time)
            .expect("linked");
    }

    pub fn write_settings(&self, text: &str) {
        let next = self.0.join("settings.next");
        fs::write(&next, text).expect("written");
        fs::set_permissions(&next, fs::Permissions::from_mode(0o640)).expect("mode");
        fs::rename(next, self.layout().settings_file()).expect("replaced");
    }
}

impl Drop for Base {
    fn drop(&mut self) {
        let _ignored = fs::remove_dir_all(&self.0);
    }
}

/// A simulated Signal that agrees with the real clock.
pub fn surroundings(host: Arc<FakeHost>) -> Surroundings<SimulatedSignal> {
    Surroundings {
        signal: SimulatedSignal::new(SystemTime::now),
        host,
        clock: Arc::new(SystemClock::new()),
    }
}

pub fn connect(layout: &Layout) -> Result<ControlClient, ClientError> {
    ControlClient::connect(&layout.control_socket(), effective_user_id(), &ClientHost)
}

pub fn ask(layout: &Layout, request: &Request) -> Result<Answer, ClientError> {
    connect(layout)?.request(request)
}

/// The administrator's connection, and what the daemon answered first.
pub fn asks(base: &Base, host: &FakeHost, request: &Request) -> (ControlClient, Answer) {
    set(&host.caller, Caller::User(ROOT_USER));
    let mut client = connect(&base.layout()).expect("connected");
    let answer = client.request(request).expect("answered");
    (client, answer)
}

/// Accepts or declines what `answer` asks to be confirmed.
pub fn decide(mut client: ControlClient, answer: &Answer, accepted: bool) -> Answer {
    let Answer::Confirm { token, .. } = answer else {
        panic!("nothing to confirm: {answer:?}");
    };
    let confirmation = Confirmation {
        token: token.clone(),
        accepted,
    };
    client.confirm(&confirmation).expect("answered")
}

/// The answer of a change that has discarded `messages` that waited, and stopped no send.
pub fn discarding(messages: u64) -> Answer {
    let withdrawal = Withdrawal {
        discarded_messages: messages,
        ..Withdrawal::default()
    };
    Answer::Ok {
        result: withdrawal.into_value(),
    }
}

pub fn removal_of(answer: &Answer) -> Removal {
    let Answer::Confirm { details, .. } = answer else {
        panic!("nothing to confirm: {answer:?}");
    };
    Removal::from_value(details.clone()).expect("a removal")
}

/// A daemon serving on its own thread until it is dropped.
pub struct RunningDaemon {
    layout: Layout,
    stop: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl RunningDaemon {
    pub fn start(base: &Base, host: Arc<FakeHost>) -> Self {
        Self::start_against(base, surroundings(host))
    }

    pub fn start_against(base: &Base, surroundings: Surroundings<SimulatedSignal>) -> Self {
        Self::start_within(base, surroundings, AppLimits::default())
    }

    pub fn start_within(
        base: &Base,
        surroundings: Surroundings<SimulatedSignal>,
        limits: AppLimits,
    ) -> Self {
        Self::start_warned(base, surroundings, limits, Warnings::default())
    }

    pub fn start_warned(
        base: &Base,
        surroundings: Surroundings<SimulatedSignal>,
        limits: AppLimits,
        warnings: Warnings,
    ) -> Self {
        let layout = base.layout();
        let (stop, stopped) = oneshot::channel();
        let (ready, is_ready) = mpsc::channel();
        let served = layout.clone();
        let thread = thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            let announce = move || ready.send(()).expect("announced");
            let until_stopped = async {
                let _stopped_or_dropped = stopped.await;
            };
            runtime
                .block_on(serve_within(
                    served,
                    surroundings,
                    warnings,
                    limits,
                    announce,
                    until_stopped,
                ))
                .expect("served");
        });
        is_ready.recv().expect("the daemon started");
        Self {
            layout,
            stop: Some(stop),
            thread: Some(thread),
        }
    }

    pub fn client(&self) -> Result<ControlClient, ClientError> {
        connect(&self.layout)
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "tests ask with requests made on the spot"
    )]
    pub fn ask(&self, request: Request) -> Result<Answer, ClientError> {
        ask(&self.layout, &request)
    }

    pub fn status(&self) -> StatusReport {
        match self.ask(Request::Status {}) {
            Ok(Answer::Ok { result }) => StatusReport::from_result(result).expect("a status"),
            other => panic!("no status: {other:?}"),
        }
    }

    pub fn reload(&self) -> Answer {
        self.ask(Request::Reload {}).expect("answered")
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let ended = thread.join();
            assert!(
                ended.is_ok() || thread::panicking(),
                "the daemon thread failed"
            );
        }
    }
}
