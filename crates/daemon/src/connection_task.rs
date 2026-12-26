//! Keeps one connection to Signal. The state decides whether to connect; this task connects,
//! waits and reports what it saw.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use sig_comm_contract::notification::Connection;
use sig_comm_core::account::Credentials;
use sig_comm_core::clock::{Clock, Passage, Stopwatch};
use sig_comm_core::host::HostSystem;
use sig_comm_core::link::LinkNumber;
use sig_comm_core::log_event::LogEvent;
use sig_comm_core::reconnect::{Backoff, STABLE_CONNECTION_TIME};
use sig_comm_core::signal_service::{
    ConnectFailure, ConnectionEvent, SignalConnection, SignalRequests, SignalService,
};
use sig_comm_platform::random::random_bytes;
use tokio::sync::{oneshot, watch};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval, sleep_until, timeout};

use crate::group_lookups::answer_about_groups;
use crate::log_files::record;
use crate::receiving::Held;
use crate::sending::send_waiting;
use crate::serve::Surroundings;
use crate::state::{AppCommand, ConnectPermission, GroupCommand, SendCommand, StateCommand};
use crate::state_thread::StateQueue;
use crate::upkeep::keep_keys_supplied;

/// How often sleep and the network are looked at.
pub(crate) const CONNECTION_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const CONNECT_TIME_LIMIT: Duration = Duration::from_secs(30);
/// A longer wait is taken in parts, asking again in between.
const LONGEST_PAUSE: Duration = Duration::from_hours(1);

/// How the task reaches the state that makes the decisions.
pub trait Decisions: Send + Sync {
    fn tell(&self, command: StateCommand) -> impl Future<Output = ()> + Send;
}

impl Decisions for StateQueue<StateCommand> {
    async fn tell(&self, command: StateCommand) {
        self.submit_waiting(command).await;
    }
}

/// What a look at the computer showed to be different.
struct Change {
    /// The computer woke or the network returned, so waiting is no longer worth it.
    is_restored: bool,
    casts_doubt_on_the_time: bool,
}

/// Looks for sleep, a changed clock and a returning network.
struct Lookout {
    host: Arc<dyn HostSystem>,
    clock: Arc<dyn Clock>,
    stopwatch: Stopwatch,
    has_network: bool,
    ticks: Interval,
}

impl Lookout {
    fn new(host: Arc<dyn HostSystem>, clock: Arc<dyn Clock>) -> Self {
        let mut ticks = interval(CONNECTION_CHECK_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self {
            stopwatch: Stopwatch::started(clock.now(), clock.awake()),
            has_network: host.has_usable_network(),
            host,
            clock,
            ticks,
        }
    }

    async fn look(&mut self, decisions: &impl Decisions) -> Change {
        let passage = self.stopwatch.lap(self.clock.now(), self.clock.awake());
        if passage != Passage::Steady {
            decisions.tell(StateCommand::TimePassed(passage)).await;
        }
        let has_network = self.host.has_usable_network();
        let has_returned = has_network && !self.has_network;
        self.has_network = has_network;
        Change {
            is_restored: has_returned || matches!(passage, Passage::Slept(_)),
            casts_doubt_on_the_time: passage.casts_doubt(),
        }
    }

    /// Looks at the computer, and says whether the open connection can go on serving.
    async fn still_serves(
        &mut self,
        decisions: &impl Decisions,
        connection: &mut impl SignalConnection,
    ) -> bool {
        let change = self.look(decisions).await;
        // Signal gives its time only when a connection opens.
        if change.casts_doubt_on_the_time {
            return false;
        }
        if change.is_restored {
            connection.check();
        }
        true
    }
}

enum Attempt<Connection> {
    Made(Connection),
    Failed(ConnectFailure),
    /// Stopped, or something was restored and a fresh attempt is better.
    Abandoned,
}

enum End {
    Stopped,
    Lost,
    ReconnectNow,
}

/// A link that was added, removed or put on hold. Never completes once nothing can change.
async fn link_changed(changes: &mut watch::Receiver<()>) {
    if changes.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// A stop, which a vanished sender also means.
pub(crate) async fn stop_requested(stopped: &mut watch::Receiver<bool>) {
    let _requested_or_gone = stopped.wait_for(|stop| *stop).await;
}

fn random_number() -> u64 {
    random_bytes().map_or(u64::MAX / 2, u64::from_le_bytes)
}

/// What tells the work over a connection that there is something to do.
#[derive(Clone)]
struct Changes {
    sends: watch::Receiver<()>,
    groups: watch::Receiver<()>,
}

/// What the daemon asks of an open connection besides receiving: its keys are kept supplied, what
/// is queued is sent and the members of groups are asked for.
async fn work_over(
    decisions: &impl Decisions,
    requests: impl SignalRequests,
    clock: Arc<dyn Clock>,
    host: Arc<dyn HostSystem>,
    link: LinkNumber,
    changes: Changes,
) -> Infallible {
    let supplying = keep_keys_supplied(decisions, requests.clone(), clock, link);
    let asking = answer_about_groups(decisions, requests.clone(), link, changes.groups);
    let sending = send_waiting(decisions, requests, host, link, changes.sends);
    tokio::join!(supplying, sending, asking).0
}

struct Connector<Signal, Decider> {
    signal: Signal,
    decisions: Decider,
    lookout: Lookout,
    backoff: Backoff,
    link_changes: watch::Receiver<()>,
    changes: Changes,
    stopped: watch::Receiver<bool>,
}

impl<Signal: SignalService, Decider: Decisions> Connector<Signal, Decider> {
    async fn run(mut self) {
        while !self.is_to_stop() {
            // Whatever changes from here on is noticed while acting on the answer.
            self.link_changes.mark_unchanged();
            match self.permission().await {
                ConnectPermission::Now(credentials, link) => {
                    self.connect_once(&credentials, link).await;
                }
                ConnectPermission::After(remaining) => self.pause(remaining).await,
                ConnectPermission::NotYet => self.pause(CONNECTION_CHECK_INTERVAL).await,
            }
        }
    }

    async fn permission(&self) -> ConnectPermission {
        let (reply, answer) = oneshot::channel();
        self.decisions.tell(StateCommand::MayConnect(reply)).await;
        answer.await.unwrap_or(ConnectPermission::NotYet)
    }

    async fn note(&self, connection: Connection) {
        let command = AppCommand::Connection(connection);
        self.decisions.tell(StateCommand::App(command)).await;
    }

    async fn connect_once(&mut self, credentials: &Credentials, link: LinkNumber) {
        self.note(Connection::Connecting).await;
        match self.attempt(credentials).await {
            Attempt::Made(connection) => self.hold(connection, link).await,
            Attempt::Failed(failure) => {
                self.note(Connection::Waiting).await;
                self.after_failure(failure, link).await;
            }
            Attempt::Abandoned => {}
        }
    }

    async fn attempt(&mut self, credentials: &Credentials) -> Attempt<Signal::Connection> {
        let connecting = timeout(CONNECT_TIME_LIMIT, self.signal.connect(credentials));
        tokio::pin!(connecting);
        loop {
            tokio::select! {
                biased;
                () = stop_requested(&mut self.stopped) => return Attempt::Abandoned,
                () = link_changed(&mut self.link_changes) => return Attempt::Abandoned,
                outcome = &mut connecting => return match outcome {
                    Ok(Ok(connection)) => Attempt::Made(connection),
                    Ok(Err(failure)) => Attempt::Failed(failure),
                    Err(_too_slow) => Attempt::Failed(ConnectFailure::Unreachable),
                },
                _ = self.lookout.ticks.tick() => {
                    if self.lookout.look(&self.decisions).await.is_restored {
                        self.backoff.reset();
                        return Attempt::Abandoned;
                    }
                }
            }
        }
    }

    async fn hold(&mut self, connection: Signal::Connection, link: LinkNumber) {
        record(LogEvent::Connected);
        self.note(Connection::Connected).await;
        let since = self.lookout.clock.awake();
        let mut held = Held::default();
        let end = self.converse(connection, link, &mut held).await;
        // An answer that was still to come over this connection is lost.
        let interrupted = SendCommand::Interrupted(link);
        self.decisions.tell(StateCommand::Send(interrupted)).await;
        self.decisions
            .tell(StateCommand::Group(GroupCommand::Interrupted))
            .await;
        held.let_go(&self.decisions).await;
        let lasted = self.lookout.clock.awake().saturating_sub(since);
        if lasted >= STABLE_CONNECTION_TIME {
            self.backoff.reset();
        }
        record(LogEvent::Disconnected(lasted));
        self.note(Connection::Waiting).await;
        if matches!(end, End::Lost) {
            let wait = self.backoff.next_wait(random_number());
            self.pause(wait).await;
        }
    }

    async fn converse(
        &mut self,
        mut connection: Signal::Connection,
        link: LinkNumber,
        held: &mut Held,
    ) -> End {
        let work = work_over(
            &self.decisions,
            connection.requests(),
            Arc::clone(&self.lookout.clock),
            Arc::clone(&self.lookout.host),
            link,
            self.changes.clone(),
        );
        tokio::pin!(work);
        loop {
            tokio::select! {
                biased;
                () = stop_requested(&mut self.stopped) => {
                    connection.close().await;
                    return End::Stopped;
                }
                () = link_changed(&mut self.link_changes) => {
                    connection.close().await;
                    return End::ReconnectNow;
                }
                _ = self.lookout.ticks.tick() => {
                    if !self.lookout.still_serves(&self.decisions, &mut connection).await {
                        connection.close().await;
                        return End::ReconnectNow;
                    }
                    held.retry(&self.decisions, link).await;
                }
                never = &mut work => match never {},
                event = connection.next_event() => match event {
                    ConnectionEvent::ServerTime(time) => {
                        self.decisions.tell(StateCommand::SignalTime(time)).await;
                    }
                    ConnectionEvent::Envelope(envelope) => {
                        let arrived = self.lookout.clock.now();
                        held.take(&self.decisions, link, envelope, arrived).await;
                    }
                    ConnectionEvent::QueueEmptied => {}
                    ConnectionEvent::Lost => return End::Lost,
                },
            }
        }
    }

    async fn after_failure(&mut self, failure: ConnectFailure, link: LinkNumber) {
        match failure {
            ConnectFailure::NotLinked => {
                self.decisions.tell(StateCommand::DeviceRemoved(link)).await;
                self.pause(CONNECTION_CHECK_INTERVAL).await;
            }
            ConnectFailure::Unreachable => {
                let wait = self.backoff.next_wait(random_number());
                record(LogEvent::ConnectFailed(wait));
                self.pause(wait).await;
            }
            ConnectFailure::DelayRequested(length) => {
                record(LogEvent::ConnectDelayed(length));
                let asked = StateCommand::SignalAskedToWait(length);
                self.decisions.tell(asked).await;
                let wait = self.backoff.next_wait(random_number());
                self.pause(wait).await;
            }
            ConnectFailure::VersionExpired => {
                self.decisions.tell(StateCommand::VersionExpired).await;
            }
        }
    }

    /// Asked to stop, or nobody is left who could ask.
    fn is_to_stop(&self) -> bool {
        *self.stopped.borrow() || self.stopped.has_changed().is_err()
    }

    /// Waits, unless stopped or something is restored, after which the waits start over.
    async fn pause(&mut self, length: Duration) {
        let until = Instant::now() + length.min(LONGEST_PAUSE);
        loop {
            tokio::select! {
                biased;
                () = stop_requested(&mut self.stopped) => return,
                () = link_changed(&mut self.link_changes) => {
                    self.backoff.reset();
                    return;
                }
                () = sleep_until(until) => return,
                _ = self.lookout.ticks.tick() => {
                    let change = self.lookout.look(&self.decisions).await;
                    if change.is_restored || change.casts_doubt_on_the_time {
                        self.backoff.reset();
                        return;
                    }
                }
            }
        }
    }
}

/// Connects, and connects again, until told to stop.
pub async fn keep_connected<Signal: SignalService>(
    surroundings: Surroundings<Signal>,
    decisions: impl Decisions,
    link_changes: watch::Receiver<()>,
    send_changes: watch::Receiver<()>,
    group_changes: watch::Receiver<()>,
    stopped: watch::Receiver<bool>,
) {
    let Surroundings {
        signal,
        host,
        clock,
    } = surroundings;
    let connector = Connector {
        signal,
        decisions,
        lookout: Lookout::new(host, clock),
        backoff: Backoff::default(),
        link_changes,
        changes: Changes {
            sends: send_changes,
            groups: group_changes,
        },
        stopped,
    };
    connector.run().await;
}
