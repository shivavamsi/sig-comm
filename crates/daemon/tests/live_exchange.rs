//! One exchange with a contact's official Signal app. M1 has no way for a person to start a send,
//! so this test does: `exchanges_a_message_with_an_official_app` uses a real account and sends a
//! real message, and runs only when asked for by name. `docs/m1-manual-tests.md` says how. The
//! same steps run here against the simulated Signal.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::env;
use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::os::fd::BorrowedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sig_comm_core::admission::DiscardReason;
use sig_comm_core::assignment::AccountIdentity;
use sig_comm_core::health::{DiskEncryption, Warnings};
use sig_comm_core::host::{Account, Caller, HostSystem, ProtectionFault};
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::DEFAULT_DATA_BUDGET_BYTES;
use sig_comm_core::link::{AccountId, LinkNumber};
use sig_comm_core::protocol_records::OurIdentity;
use sig_comm_core::send_permission::SendRefusal;
use sig_comm_core::send_state::{SendId, SendOutcome, SendResult};
use sig_comm_core::signal_service::SignalService;
use sig_comm_core::text_message::EventId;
use sig_comm_daemon::connection_task::keep_connected;
use sig_comm_daemon::instance_lock::InstanceLock;
use sig_comm_daemon::serve::Surroundings;
use sig_comm_daemon::state::{DaemonState, SendCommand, StateCommand};
use sig_comm_daemon::state_thread::StateQueue;
use sig_comm_platform::Host;
use sig_comm_platform::awake_time::SystemClock;
use sig_comm_platform::private_files::{effective_user_id, prepare_private_folder};
use sig_comm_signal::connection::SignalNetwork;
use sig_comm_signal::simulation::messages::Written;
use sig_comm_store::Store;
use support::connection::{TestClock, within};
use support::gateway::{A_WHILE, Gateway};
use support::{FIRST_ACCOUNT, FakeHost};
use tokio::sync::{oneshot, watch};
use tokio::time::sleep;

/// A user ID that no account has.
const APP_USER: u32 = 4_000_000_000;

/// The computer as it is, with an app of the exchange's own for the contact while the settings name
/// none: a text of a chat that no app has is discarded, and this run is there to see it arrive.
struct WithAnApp {
    inner: Arc<dyn HostSystem>,
    settings: PathBuf,
    /// Where the settings with the app are put together.
    scratch: PathBuf,
    chat: String,
}

impl WithAnApp {
    fn with_the_app(&self, mut settings: File) -> std::io::Result<File> {
        let mut text = String::new();
        settings.read_to_string(&mut text)?;
        // Settings that name apps of their own are left as they are.
        if !text.contains("[apps") {
            let chat = &self.chat;
            let app =
                format!("\n[apps.live-exchange]\nuser_id = {APP_USER}\nchats = [\"{chat}\"]\n");
            text.push_str(&app);
        }
        fs::write(&self.scratch, text)?;
        let complete = File::open(&self.scratch);
        fs::remove_file(&self.scratch)?;
        complete
    }
}

impl HostSystem for WithAnApp {
    fn disk_encryption(&self) -> DiskEncryption {
        self.inner.disk_encryption()
    }

    fn caller(&self, connection: BorrowedFd<'_>) -> Caller {
        self.inner.caller(connection)
    }

    fn account(&self, user_id: u32) -> Account {
        if user_id == APP_USER {
            return Account::Ordinary;
        }
        self.inner.account(user_id)
    }

    fn open_protected_file(&self, path: &Path) -> Result<File, ProtectionFault> {
        let file = self.inner.open_protected_file(path)?;
        if path != self.settings {
            return Ok(file);
        }
        self.with_the_app(file)
            .map_err(|_cause| ProtectionFault::Unavailable)
    }

    fn has_usable_network(&self) -> bool {
        self.inner.has_usable_network()
    }

    fn account_name(&self, user_id: u32) -> Option<String> {
        if user_id == APP_USER {
            return Some("live-exchange".to_owned());
        }
        self.inner.account_name(user_id)
    }

    fn account_identity(&self, user_id: u32) -> Option<AccountIdentity> {
        if user_id == APP_USER {
            return Some(AccountIdentity::from_bytes([0x11; 16]));
        }
        self.inner.account_identity(user_id)
    }

    /// The exchange serves no socket, so nobody is let in.
    fn admit_to_folder(&self, _folder: &Path, _account_names: &[String]) -> bool {
        true
    }
}

/// How long the person holding the contact's phone has to answer.
const TIME_TO_ANSWER: Duration = Duration::from_mins(2);

struct Exchange {
    send: Result<SendId, SendRefusal>,
    result: Option<SendResult>,
    /// The texts from the contact that arrived during this run.
    received: Vec<String>,
    /// Every text from the contact that waits for an app, whenever it arrived.
    waiting: Vec<String>,
    /// How many messages the daemon has thrown away, and why.
    discarded: Vec<(DiscardReason, u64)>,
}

fn report(line: &str) {
    std::io::stdout()
        .write_all(format!("{line}\n").as_bytes())
        .expect("reported");
}

fn open_data(layout: &Layout) -> Store {
    Store::open(&layout.data_folder(), DEFAULT_DATA_BUDGET_BYTES).unwrap_or_else(|error| {
        panic!("the data cannot be opened ({error:?}); is the daemon stopped?")
    })
}

fn waiting_from(store: &Store, link: LinkNumber, contact: AccountId) -> Vec<(EventId, String)> {
    let events = store.waiting_events(link).expect("read");
    events
        .into_iter()
        .filter(|event| event.sender == contact)
        .map(|event| (event.id, event.text.as_str().to_owned()))
        .collect()
}

/// Sends `text` to the contact named `alias` and takes in what arrives for `time_to_answer`.
async fn exchange<Signal: SignalService>(
    layout: Layout,
    surroundings: Surroundings<Signal>,
    alias: &str,
    text: &str,
    time_to_answer: Duration,
) -> Exchange {
    let owner = effective_user_id();
    prepare_private_folder(&layout.run_folder(), owner).expect("a run folder of our own");
    // Held until the end, so that no daemon starts in the meantime.
    let _instance = InstanceLock::acquire(&layout.daemon_lock(), owner)
        .unwrap_or_else(|error| panic!("stop the daemon first ({error:?})"));
    let store = open_data(&layout);
    let link = store.link().expect("read").expect("linked").number;
    let contact = store
        .contacts(link)
        .expect("read")
        .into_iter()
        .find(|contact| contact.name.to_string() == alias)
        .unwrap_or_else(|| panic!("no contact is named {alias}; approve one first"))
        .account;
    let before = waiting_from(&store, link, contact);
    drop(store);

    let Surroundings {
        signal,
        host,
        clock,
    } = surroundings;
    let signal = Arc::new(signal);
    let host: Arc<dyn HostSystem> = Arc::new(WithAnApp {
        inner: host,
        settings: layout.settings_file(),
        scratch: layout.run_folder().join("live-exchange-settings.toml"),
        chat: alias.to_owned(),
    });
    let mut state = DaemonState::start(
        layout.clone(),
        Arc::clone(&host),
        Arc::clone(&clock),
        Warnings::default(),
        signal.trust_roots(),
    );
    let _listener = support::connection::listen(&mut state, APP_USER, "live-exchange");
    let link_changes = state.link_changes();
    let send_changes = state.send_changes();
    let group_changes = state.group_changes();
    let (queue, state_thread) = StateQueue::start(state).expect("a state thread");
    let (stop, stopped) = watch::channel(false);
    let connection = keep_connected(
        Surroundings {
            signal,
            host,
            clock,
        },
        queue.clone(),
        link_changes,
        send_changes,
        group_changes,
        stopped,
    );
    let sending = async {
        let (reply, answer) = oneshot::channel();
        let command = SendCommand::Queue {
            chat: contact,
            text: text.to_owned(),
            reply,
        };
        queue.submit(StateCommand::Send(command)).expect("room");
        let send = answer.await.expect("answered");
        match &send {
            Ok(_) => report(&format!("Sending \"{text}\".")),
            Err(refusal) => report(&format!("The send was refused: {refusal:?}.")),
        }
        let seconds = time_to_answer.as_secs();
        report(&format!(
            "Answer from the contact's phone now. Listening for {seconds} seconds."
        ));
        sleep(time_to_answer).await;
        stop.send(true).expect("connected until told to stop");
        send
    };
    let ((), send) = tokio::join!(connection, sending);
    drop(queue);
    state_thread.join().expect("the state thread ended");

    let store = open_data(&layout);
    let result = send.ok().and_then(|id| {
        let found = store.send_result(id).expect("read");
        found.map(|(_, result)| result)
    });
    let waiting = waiting_from(&store, link, contact);
    let received = waiting
        .iter()
        .filter(|(id, _)| !before.iter().any(|(held, _)| held == id))
        .map(|(_, text)| text.clone())
        .collect();
    let discarded = store.discards().expect("read");
    Exchange {
        send,
        result,
        received,
        waiting: waiting.into_iter().map(|(_, text)| text).collect(),
        discarded: discarded
            .into_iter()
            .map(|discard| (discard.reason, discard.count))
            .collect(),
    }
}

#[tokio::test(start_paused = true)]
async fn carries_out_the_exchange_against_the_simulated_signal() {
    let mut gateway = Gateway::never_written().await;
    gateway
        .alex
        .start_session(FIRST_ACCOUNT, OurIdentity::Account);
    drop(gateway.stop().await);
    // As on the computer of a person who has no app yet.
    gateway.computer.base.write_settings("");
    // The state has a thread of its own here, which paused time would run ahead of.
    tokio::time::resume();
    let computer = &gateway.computer;
    let surroundings = Surroundings {
        signal: computer.signal.clone(),
        host: Arc::<FakeHost>::clone(&computer.host),
        clock: Arc::<TestClock>::clone(&computer.clock),
    };
    let alex = &mut gateway.alex;
    let answering = async {
        within(A_WHILE, || computer.signal.submissions() >= 1).await;
        computer.signal.send(&alex.writes(&Written::text("got it")));
    };
    let exchanging = exchange(
        computer.base.layout(),
        surroundings,
        "alex",
        "are you there",
        Duration::from_secs(5),
    );

    let (exchange, ()) = tokio::join!(exchanging, answering);

    assert!(exchange.send.is_ok(), "{:?}", exchange.send);
    let outcome = exchange.result.map(|result| result.outcome);
    assert_eq!(outcome, Some(SendOutcome::Sent));
    assert_eq!(exchange.received, ["got it"]);
    assert_eq!(exchange.waiting, ["got it"]);
    assert_eq!(exchange.discarded, []);
    assert_eq!(alex.reads()[0].text, "are you there");
}

fn setting(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("set {name}; see docs/m1-manual-tests.md"))
}

#[tokio::test]
#[ignore = "sends a real message from a real account"]
async fn exchanges_a_message_with_an_official_app() {
    let layout = Layout::new(Path::new(&setting("SIG_COMM_BASE_FOLDER")));
    let alias = setting("SIG_COMM_CONTACT");
    let surroundings = Surroundings {
        signal: SignalNetwork::new(),
        host: Arc::new(Host),
        clock: Arc::new(SystemClock::new()),
    };
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).expect("now");
    let text = format!("sig-comm live test {}", since_epoch.as_secs());

    let exchange = exchange(layout, surroundings, &alias, &text, TIME_TO_ANSWER).await;

    report(&format!("Result of the send: {:?}", exchange.result));
    report(&format!("Received now: {:?}", exchange.received));
    report(&format!("Waiting for an app: {:?}", exchange.waiting));
    report(&format!("Discarded so far: {:?}", exchange.discarded));
    let outcome = exchange.result.map(|result| result.outcome);
    assert_eq!(outcome, Some(SendOutcome::Sent), "{:?}", exchange.send);
    assert!(!exchange.received.is_empty(), "nothing came from {alias}");
}
