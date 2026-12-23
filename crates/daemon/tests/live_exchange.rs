//! One exchange with a contact's official Signal app. M1 has no way for a person to start a send,
//! so this test does: `exchanges_a_message_with_an_official_app` uses a real account and sends a
//! real message, and runs only when asked for by name. `docs/m1-manual-tests.md` says how. The
//! same steps run here against the simulated Signal.

#![allow(clippy::panic, reason = "a test fails by panicking")]

mod support;

use std::env;
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sig_comm_core::admission::DiscardReason;
use sig_comm_core::health::Warnings;
use sig_comm_core::layout::Layout;
use sig_comm_core::limits::DEFAULT_DATA_BUDGET_BYTES;
use sig_comm_core::link::{AccountId, LinkNumber};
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
use support::FakeHost;
use support::connection::{TestClock, within};
use support::gateway::{A_WHILE, Gateway};
use tokio::sync::{oneshot, watch};
use tokio::time::sleep;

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
    let state = DaemonState::start(
        layout.clone(),
        Arc::clone(&host),
        Arc::clone(&clock),
        Warnings::default(),
        signal.trust_roots(),
    );
    let link_changes = state.link_changes();
    let send_changes = state.send_changes();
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
    let mut gateway = Gateway::new().await;
    drop(gateway.stop().await);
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
    let mut waiting = exchange.waiting;
    waiting.sort_unstable();
    assert_eq!(waiting, ["got it", "hello there"]);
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
