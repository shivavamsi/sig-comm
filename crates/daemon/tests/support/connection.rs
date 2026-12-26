//! A daemon's connection task with simulated Signal, clock and computer, all on paused time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use sig_comm_contract::status::StatusReport;
use sig_comm_core::clock::Clock;
use sig_comm_core::health::Warnings;
use sig_comm_core::signal_service::SignalService;
use sig_comm_daemon::connection_task::{Decisions, keep_connected};
use sig_comm_daemon::serve::Surroundings;
use sig_comm_daemon::state::{AppCommand, DaemonState, SessionKey, StateCommand};
use sig_comm_daemon::state_thread::Worker;
use sig_comm_signal::simulation::SimulatedSignal;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

use super::{APP_WITH_ALEX, Base, FakeHost};

/// Hold a real hello open while a test drives the state directly, without a socket.
pub fn listen(state: &mut DaemonState, user_id: u32, name: &str) -> Arc<SessionKey> {
    let (reply, mut answer) = tokio::sync::oneshot::channel();
    state.handle(StateCommand::App(AppCommand::Hello {
        user_id,
        app: sig_comm_core::name::Name::parse(name).expect("app name"),
        chat: None,
        reply,
    }));
    answer
        .try_recv()
        .expect("answered")
        .expect("authorized listener")
        .session
}

/// The calendar keeps running while the computer sleeps, and the administrator may set it.
pub struct TestClock {
    started: Instant,
    slept: Mutex<Duration>,
    ahead: Mutex<Duration>,
    behind: Mutex<Duration>,
    fails_next_awake_reading: AtomicBool,
}

impl TestClock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
            slept: Mutex::default(),
            ahead: Mutex::default(),
            behind: Mutex::default(),
            fails_next_awake_reading: AtomicBool::new(false),
        }
    }

    /// The time as Signal knows it.
    pub fn true_time(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH
            + Duration::from_hours(500_000)
            + self.started.elapsed()
            + *self.slept.lock().expect("unpoisoned")
    }

    pub fn computer_sleeps(&self, length: Duration) {
        *self.slept.lock().expect("unpoisoned") += length;
    }

    /// Stands in for a defect: the next reading of the time awake panics.
    pub fn panic_on_next_reading_of_awake(&self) {
        self.fails_next_awake_reading.store(true, Ordering::Relaxed);
    }

    /// How far the computer's clock is from the true time.
    pub fn set(&self, ahead: Duration, behind: Duration) {
        *self.ahead.lock().expect("unpoisoned") = ahead;
        *self.behind.lock().expect("unpoisoned") = behind;
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        self.true_time() + *self.ahead.lock().expect("unpoisoned")
            - *self.behind.lock().expect("unpoisoned")
    }

    fn awake(&self) -> Duration {
        let fails = self.fails_next_awake_reading.swap(false, Ordering::Relaxed);
        assert!(!fails, "a defect put there by a test");
        self.started.elapsed()
    }
}

/// The state, asked directly rather than through its thread, so that time stays simulated.
#[derive(Clone)]
pub struct Direct(Arc<Mutex<DaemonState>>);

impl Direct {
    pub fn report(&self) -> StatusReport {
        self.0.lock().expect("unpoisoned").report()
    }

    pub fn handle(&self, command: StateCommand) {
        self.0.lock().expect("unpoisoned").handle(command);
    }

    pub fn link_changes(&self) -> watch::Receiver<()> {
        self.0.lock().expect("unpoisoned").link_changes()
    }

    pub fn send_changes(&self) -> watch::Receiver<()> {
        self.0.lock().expect("unpoisoned").send_changes()
    }

    pub fn group_changes(&self) -> watch::Receiver<()> {
        self.0.lock().expect("unpoisoned").group_changes()
    }
}

impl Decisions for Direct {
    async fn tell(&self, command: StateCommand) {
        self.handle(command);
    }
}

pub struct Computer {
    pub base: Base,
    pub host: Arc<FakeHost>,
    pub clock: Arc<TestClock>,
    pub signal: SimulatedSignal,
}

impl Computer {
    /// A computer whose daemon is already linked, and which trusts nobody and has no app.
    pub fn new() -> Self {
        let computer = Self::unlinked();
        computer.base.write_settings("");
        computer.base.link_at(computer.clock.true_time());
        computer
    }

    pub fn unlinked() -> Self {
        let base = Base::new();
        base.write_settings(APP_WITH_ALEX);
        let clock = Arc::new(TestClock::new());
        let signals_clock = Arc::clone(&clock);
        Self {
            base,
            host: Arc::new(FakeHost::default()),
            signal: SimulatedSignal::new(move || signals_clock.true_time()),
            clock,
        }
    }

    pub fn start_daemon(&self) -> ConnectionDaemon {
        self.start(false)
    }

    pub fn start_listening(&self) -> ConnectionDaemon {
        self.start(true)
    }

    fn start(&self, listen_for_alex: bool) -> ConnectionDaemon {
        let host = Arc::clone(&self.host);
        let clock: Arc<dyn Clock> = Arc::<TestClock>::clone(&self.clock);
        let mut state = DaemonState::start(
            self.base.layout(),
            host,
            Arc::clone(&clock),
            Warnings::default(),
            self.signal.trust_roots(),
        );
        let listener = listen_for_alex.then(|| listen(&mut state, 502, "terminal"));
        let state = Direct(Arc::new(Mutex::new(state)));
        let surroundings = Surroundings {
            signal: self.signal.clone(),
            host: Arc::<FakeHost>::clone(&self.host),
            clock,
        };
        let (stop, stopped) = watch::channel(false);
        let link_changes = state.link_changes();
        let send_changes = state.send_changes();
        let group_changes = state.group_changes();
        let task = tokio::spawn(keep_connected(
            surroundings,
            state.clone(),
            link_changes,
            send_changes,
            group_changes,
            stopped,
        ));
        ConnectionDaemon {
            state,
            stop,
            task,
            _listener: listener,
        }
    }

    /// Waits for a new connection that works, and reports how long it took.
    pub async fn reconnects_after(&self, interruption: impl FnOnce()) -> Duration {
        let before = self.signal.attempts().len();
        interruption();
        within(Duration::from_secs(30), || {
            self.signal.attempts().len() > before && self.signal.is_connected()
        })
        .await
    }

    pub async fn connects(&self) -> Duration {
        within(Duration::from_secs(30), || self.signal.is_connected()).await
    }

    pub fn set_network(&self, is_there: bool) {
        super::set(&self.host.has_network, is_there);
        self.signal.set_reachable(is_there);
    }
}

pub struct ConnectionDaemon {
    pub state: Direct,
    _listener: Option<Arc<SessionKey>>,
    stop: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl ConnectionDaemon {
    /// Ends the task where it stands, as a killed process would.
    pub async fn crash(self) {
        self.task.abort();
        let _aborted = self.task.await;
    }

    pub async fn stop(self) {
        let _already_stopped = self.stop.send(true);
        timeout(Duration::from_secs(5), self.task)
            .await
            .expect("stopped within five seconds")
            .expect("the task did not fail");
    }

    /// Drops what would ask for a stop, without asking.
    pub async fn abandon(self) {
        drop(self.stop);
        timeout(Duration::from_secs(5), self.task)
            .await
            .expect("ended within five seconds")
            .expect("the task did not fail");
    }
}

/// Waits until `condition` holds, failing when it takes longer than `limit`.
pub async fn within(limit: Duration, condition: impl Fn() -> bool) -> Duration {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < limit, "not within {limit:?}");
        sleep(Duration::from_millis(100)).await;
    }
    started.elapsed()
}
